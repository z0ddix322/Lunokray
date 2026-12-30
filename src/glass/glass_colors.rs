//! Compare the material outside artwork, labels, reflections and rounded edges.
use crate::{
    config::COLORS,
    graphics::Renderer,
    layout::Place,
    panel_color::{MenuStyle, Paint},
};

fn surface(height: f32) -> Place {
    Place {
        x: 8.,
        bottom: height + 8.,
        w: 176.,
        h: height,
        r: 22.,
        alpha: 1.,
    }
}

fn interior(renderer: &Renderer, p: Place) -> [[u8; 4]; 2] {
    let width = renderer.surface.size.cx as usize;
    let rect = p.rect();
    [(0.5, 0.5), (0.32, 0.38)].map(|(u, v)| {
        let x = (rect.x + rect.w * u) as usize;
        let y = (rect.y + rect.h * v) as usize;
        let i = (y * width + x) * 4;
        renderer.surface.pixels()[i..i + 4].try_into().unwrap()
    })
}

fn expected(paint: Paint) -> [u8; 4] {
    // Layered windows pass clicks through pixels with no coverage.
    let a = ((255 * u32::from(100 - paint.transparency) + 50) / 100).max(1);
    let byte = |n: u32| ((((paint.rgb >> n) & 255) * a + 127) / 255) as u8;
    [byte(0), byte(8), byte(16), a as u8]
}

#[test]
fn expanding_a_tinted_strip_keeps_the_menu_colour_and_clickable_alpha() {
    let mut r = Renderer::new(192, 560, 0, 0, 1.).unwrap();
    for level in 0..=3 {
        r.set_glass(level, COLORS[7]);
        assert_eq!(r.glass_active(), level != 0);
        for islands in [false, true] {
            for (rgb, transparency) in [
                (0x000000, 29),
                (0x13283f, 0),
                (0xf5eede, 37),
                (0x60458f, 99),
                (0xeaf3ff, 100),
            ] {
                let paint = Paint { rgb, transparency };
                let style = MenuStyle {
                    paint: Some(paint),
                    glass: level,
                    glass_tint: COLORS[7],
                    islands,
                    height: 44.,
                    ..MenuStyle::default()
                };
                let menu = surface(544.);
                r.begin();
                r.context_backdrop(menu, style);
                r.finish().unwrap();
                let reference = interior(&r, menu);
                let wanted = expected(paint);
                for height in [44., 68., 126., 140., 544.] {
                    let panel = surface(height);
                    r.begin();
                    r.bar_backdrop(panel, false, islands, Some(paint));
                    r.finish().unwrap();
                    let actual = interior(&r, panel);
                    assert_eq!(actual, reference, "height {height}, {style:?}");
                    for pixel in actual {
                        for (a, b) in pixel.into_iter().zip(wanted) {
                            assert!(
                                a.abs_diff(b) <= 1,
                                "BGRA {pixel:?} vs {wanted:?}, height {height}, {style:?}"
                            );
                        }
                        if transparency == 100 {
                            assert_eq!(pixel[3], 1);
                        }
                    }
                }
            }
        }
    }
}
