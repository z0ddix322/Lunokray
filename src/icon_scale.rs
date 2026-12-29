//! Scale application icons and compact media tiles in premultiplied BGRA.
//! The two passes stay in floating point until the final alpha clamp.
use crate::ui::Image;

struct Kernel {
    rows: Vec<(usize, usize, usize)>,
    weights: Vec<f32>,
}

fn lanczos(x: f32) -> f32 {
    let a = std::f32::consts::PI * x;
    if x.abs() >= 3. {
        0.
    } else if a.abs() < 0.0001 {
        1.
    } else {
        a.sin() * (a / 3.).sin() * 3. / (a * a)
    }
}
impl Kernel {
    fn new(input: usize, output: usize, scale: f32) -> Self {
        let mut rows = Vec::with_capacity(output);
        let mut weights = Vec::with_capacity(8 * input.max(output));
        let footprint = scale.max(1.);
        for dst in 0..output {
            let at = (dst as f32 + 0.5 - output as f32 * 0.5) * scale + input as f32 * 0.5 - 0.5;
            let radius = 3. * footprint;
            let start = ((at - radius).ceil() as usize).min(input);
            let stop = ((at + radius + 1.).floor() as usize).min(input);
            let base = weights.len();
            if at >= -0.5 && at < input as f32 - 0.5 {
                for src in start..stop {
                    weights.push(lanczos((src as f32 - at) / footprint));
                }
                let sum: f32 = weights[base..].iter().sum();
                if sum.abs() > 0.00001 {
                    for k in &mut weights[base..] {
                        *k /= sum;
                    }
                }
            }
            rows.push((start, base, weights.len()));
        }
        Self { rows, weights }
    }
    fn line(&self, dst: usize) -> (usize, &[f32]) {
        let (first, a, b) = self.rows[dst];
        (first, &self.weights[a..b])
    }
}

/// A square icon fitted to its final physical size. This is also used to
/// bound the memory occupied by the Shell image before it reaches the UI.
pub fn resize(src: &Image, size: u32) -> Image {
    if !(1..=512).contains(&size)
        || !(1..=512).contains(&src.w)
        || !(1..=512).contains(&src.h)
        || src.bgra.len() != (src.w * src.h * 4) as usize
        || (size == src.w && size == src.h)
    {
        return src.clone();
    }
    scaled(src.w, src.h, &src.bgra, size, src.w.max(src.h))
}

/// Fill a square thumbnail with the centre of the original media art,
/// preserving its aspect ratio. Callers validate decoded frame sizes.
pub fn cover(src: &Image, size: u32) -> Image {
    if !(1..=512).contains(&size)
        || !(1..=800).contains(&src.w)
        || !(1..=800).contains(&src.h)
        || src.bgra.len() != (src.w * src.h * 4) as usize
        || (size == src.w && size == src.h)
    {
        return src.clone();
    }
    scaled(src.w, src.h, &src.bgra, size, src.w.min(src.h))
}

/// Make the compact master before the expanded player's gradient is applied.
/// This runs on the media worker. 160px covers a 30-DIP tile up to 500%.
pub fn media_master(side: u32, pixels: &[u8]) -> Image {
    if side <= 160 || side > 800 || pixels.len() != (side * side * 4) as usize {
        return Image::new(side, side, pixels.to_vec());
    }
    scaled(side, side, pixels, 160, side)
}

fn scaled(width: u32, height: u32, bytes: &[u8], size: u32, extent: u32) -> Image {
    // Clip the source before applying the filter. Pixels just outside a
    // centred cover crop must not bleed onto its first or last column.
    let stride = width as usize;
    let (w, h, d) = (
        width.min(extent) as usize,
        height.min(extent) as usize,
        size as usize,
    );
    let (left, top) = ((stride - w) / 2, (height as usize - h) / 2);
    let scale = extent as f32 / d as f32;
    let horizontal = Kernel::new(w, d, scale);
    let vertical = (h != w).then(|| Kernel::new(h, d, scale));
    let vertical = vertical.as_ref().unwrap_or(&horizontal);
    let mut tmp = vec![[0f32; 4]; h * d];
    for (row, dst) in bytes
        .chunks_exact(4 * stride)
        .skip(top)
        .zip(tmp.chunks_exact_mut(d))
    {
        let pixels = &row.as_chunks::<4>().0[left..left + w];
        for (x, out) in dst.iter_mut().enumerate() {
            let (start, taps) = horizontal.line(x);
            for (p, &weight) in pixels[start..].iter().zip(taps) {
                for c in 0..4 {
                    out[c] += p[c] as f32 * weight;
                }
            }
        }
    }
    let mut dst = vec![0u8; d * d * 4];
    let mut line = vec![[0f32; 4]; d];
    for (y, row) in dst.chunks_exact_mut(d * 4).enumerate() {
        let (first, taps) = vertical.line(y);
        line.fill([0.; 4]);
        for (input, &weight) in tmp[first * d..].chunks_exact(d).zip(taps) {
            for (p, out) in input.iter().zip(&mut line) {
                for c in 0..4 {
                    out[c] += p[c] * weight;
                }
            }
        }
        for (p, v) in row.as_chunks_mut::<4>().0.iter_mut().zip(&line) {
            let a = (v[3] + 0.5) as u8;
            p[3] = a;
            for c in 0..3 {
                p[c] = ((v[c] + 0.5) as u8).min(a);
            }
        }
    }
    Image::new(size, size, dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn media_preserves_crop_and_prefilters_high_frequency_art() {
        let mut pixels = [100u8, 100, 100, 255].repeat(480 * 240);
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if !(120..360).contains(&(i % 480)) {
                p.copy_from_slice(&[0, 0, 244, 255]);
            }
        }
        let wide = Image::new(480, 240, pixels);
        let square = cover(&wide, 30);
        assert!(
            square
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] >= 98 && p[2] <= 103 && p[3] == 255)
        );
        let mut checker = [0, 0, 0, 255].repeat(800 * 800);
        for (i, p) in checker.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (i / 800 + i) % 2 == 1 {
                p.fill(255);
            }
        }
        let master = media_master(800, &checker);
        assert_eq!((master.w, master.h), (160, 160));
        for n in [26, 30, 38, 45, 53, 60, 90, 150] {
            let tile = cover(&master, n);
            assert!(
                tile.bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| (122..=133).contains(&p[0]) && p[3] == 255)
            );
        }
    }

    #[test]
    fn exact_size_no_copy_and_no_recolor() {
        let img = Image::new(26, 26, [10, 20, 30, 40].repeat(26 * 26));
        assert!(Arc::ptr_eq(&img.bgra, &resize(&img, 26).bgra));
        for n in [16, 24, 29, 60, 128] {
            let out = resize(&img, n);
            assert!(
                out.bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [10, 20, 30, 40])
            );
        }
    }
    #[test]
    fn antialiases_fine_detail_without_alpha_bleed() {
        let mut data = vec![0; 128 * 128 * 4];
        for (i, p) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (i / 128 + i) % 2 == 1 {
                p.copy_from_slice(&[0, 255, 255, 255]);
            }
        }
        let src = Image::new(128, 128, data);
        let out = resize(&src, 26);
        for p in out.bgra.as_chunks::<4>().0 {
            assert!(p[0] == 0 && p[1] == p[3] && p[2] == p[3] && (120..=135).contains(&p[3]));
        }
    }
    #[test]
    fn transparent_edges_and_non_square_sources() {
        let src = Image::new(48, 24, [255, 128, 0, 255].repeat(48 * 24));
        let out = resize(&src, 24);
        assert!(out.bgra[..6 * 24 * 4].iter().all(|&b| b == 0));
        assert!(
            out.bgra[6 * 24 * 4..18 * 24 * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255, 128, 0, 255])
        );
        let logo = Image::new(
            32,
            32,
            [
                [0u8; 4].repeat(500),
                [251, 120, 240, 251].repeat(24),
                [0; 4].repeat(500),
            ]
            .concat(),
        );
        for n in [15, 25, 48, 87] {
            assert!(
                resize(&logo, n)
                    .bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|&c| c <= p[3]))
            );
        }
    }
}
