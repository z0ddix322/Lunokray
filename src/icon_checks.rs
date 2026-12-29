//! Render only local system application artwork on an offscreen Direct2D surface.
use super::{Image, Ui, os};
use crate::{edit::Editor, graphics::Renderer, layout::Place, ui::INK};
use std::{path::PathBuf, time::Instant};

fn samples() -> Vec<Image> {
    let windows = std::env::var("WINDIR").unwrap();
    let pf = std::env::var("ProgramFiles").unwrap();
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap();
    let paths = [
        format!(r"{windows}\explorer.exe"),
        format!(r"{pf}\Google\Chrome\Application\chrome.exe"),
        format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
        format!(r"{windows}\System32\Taskmgr.exe"),
        format!(r"{windows}\System32\notepad.exe"),
        format!(r"{windows}\System32\control.exe"),
        r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(),
        r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App".into(),
        r"shell:AppsFolder\Microsoft.Windows.Photos_8wekyb3d8bbwe!App".into(),
        r"shell:AppsFolder\Microsoft.Paint_8wekyb3d8bbwe!App".into(),
    ];
    paths.iter().filter_map(|s| os::icon(s)).collect()
}

fn sheet(images: &[Image], dpi: f32, folder: &std::path::Path) {
    let mut r = Renderer::new((520. * dpi) as i32, (160. * dpi) as i32, 0, 0, dpi).unwrap();
    let mut editor = Editor::default();
    let mut timings = Vec::new();
    for frame in 0..10 {
        let mut ui = Ui::new(520., 160., 0xffb49aff);
        let start = Instant::now();
        for (i, img) in images.iter().enumerate() {
            for (row, size) in [26., 29., 36.].iter().copied().enumerate() {
                let x = if row < 2 {
                    12. + 37. * i as f32 + (37. - size) * 0.5
                } else {
                    52. * i as f32 + (52. - size) * 0.5
                };
                let y = if row < 2 {
                    row as f32 * 46. + (43. - size) * 0.5
                } else {
                    110.25
                };
                ui.app_icon(x, y, size, img);
            }
        }
        let layer = r.texture(ui, 0., &mut editor).unwrap();
        let p = Place {
            x: 0.,
            bottom: 160.,
            w: 520.,
            h: 160.,
            r: 0.,
            alpha: 1.,
        };
        r.begin();
        r.backdrop(p, INK);
        r.composite(&layer.bmp, p, 1.).unwrap();
        r.finish().unwrap();
        timings.push(start.elapsed().as_micros());
        let pixels = r.surface.pixels();
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[1] > 80)
                .count()
                > 350
        );
        if frame == 0 {
            let mut raw = Vec::new();
            raw.extend(b"BM");
            raw.extend((54 + pixels.len() as u32).to_le_bytes());
            raw.extend([0; 4]);
            raw.extend(54u32.to_le_bytes());
            raw.extend(40u32.to_le_bytes());
            raw.extend(r.surface.size.cx.to_le_bytes());
            raw.extend((-r.surface.size.cy).to_le_bytes());
            raw.extend([1, 0, 32, 0]);
            raw.extend([0; 24]);
            raw.extend(pixels);
            std::fs::write(
                folder.join(format!("icons-{}.bmp", (100. * dpi) as usize)),
                raw,
            )
            .unwrap();
        }
    }
    let cold = timings.remove(0);
    timings.sort();
    println!("dpi={dpi} first={cold}us cached={}us", timings[4]);
}
#[test]
#[ignore = "offscreen rendering of Windows icons"]
fn render_desktop_icons() {
    let root = PathBuf::from(std::env::var_os("ORBITA_ICON_CHECK").unwrap());
    std::fs::create_dir_all(&root).unwrap();
    let _com = os::Apartment::new();
    let images = samples();
    println!(
        "icons={} source widths={:?}",
        images.len(),
        images.iter().map(|x| x.w).collect::<Vec<_>>()
    );
    assert!(images.len() >= 3);
    for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
        sheet(&images, dpi, &root)
    }
}

// Compare the real Chrome executable icon to the small player using a
// synthetic, MediaSession-sized sample. No session or browser is opened.
fn tile_sample(icon: &Image, edge: u32, padded: u32) -> Image {
    let source = crate::icon_scale::resize(icon, edge);
    let mut tile = vec![0; (padded * padded * 4) as usize];
    let border = (padded - edge) / 2;
    for y in 0..edge {
        let start = (((y + border) * padded + border) * 4) as usize;
        let row = (y * edge * 4) as usize;
        tile[start..start + (edge * 4) as usize]
            .copy_from_slice(&source.bgra[row..row + (edge * 4) as usize]);
    }
    Image::new(padded, padded, tile)
}

fn old_tile(art: &Image) -> Image {
    let n = art.w.min(110);
    let mut tile = Vec::new();
    let pick = |i: u32| ((2 * i + 1) * art.w / (2 * n)).min(art.w - 1);
    for y in 0..n {
        for x in 0..n {
            let i = (4 * (pick(y) * art.w + pick(x))) as usize;
            tile.extend_from_slice(&art.bgra[i..i + 4]);
        }
    }
    Image::new(n, n, tile)
}

#[test]
#[ignore = "offscreen player comparison using the installed Chrome icon only"]
fn render_media_icon() {
    use crate::{sound::media_tile, ui::Draw};
    let root = PathBuf::from(std::env::var_os("ORBITA_ICON_CHECK").unwrap());
    std::fs::create_dir_all(&root).unwrap();
    let _com = os::Apartment::new();
    let pf = std::env::var("ProgramFiles").unwrap();
    let icon = os::icon(&format!(r"{pf}\Google\Chrome\Application\chrome.exe")).unwrap();
    let art = tile_sample(&icon, 150, 150);
    let small = old_tile(&art);
    let cover = Image::new(150, 150, [128, 192, 244, 255].repeat(150 * 150));
    for n in [150, 128, 96, 64, 48, 32, 24, 16] {
        let tile = tile_sample(&icon, n, 150);
        let mut ui = Ui::new(254., 44., 0xffb49aff);
        media_tile(&mut ui, Some(&tile), Some(&icon), &cover);
        assert!(
            matches!(ui.ops.as_slice(), [Draw::AppIcon(_, _, _)]),
            "failed to recover {n}px placeholder"
        );
    }
    for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
        let mut r = Renderer::new(
            (254f32 * dpi).round() as i32,
            (44f32 * dpi).round() as i32,
            0,
            0,
            dpi,
        )
        .unwrap();
        let p = Place {
            x: 0.,
            bottom: 44.,
            w: 254.,
            h: 44.,
            r: 22.,
            alpha: 1.,
        }
        .aligned(dpi);
        let mut draw = |kind: u8| {
            let mut ui = Ui::new(254., 44., 0xffb49aff);
            match kind {
                0 => {
                    ui.image(8.5, 7., 30., 30., 8., &small);
                    ui.image(8.5, 7., 30., 30., 8., &art);
                }
                1 => media_tile(&mut ui, Some(&art), Some(&icon), &cover),
                2 => ui.app_icon(8.5, 7., 30., &icon),
                3 => media_tile(&mut ui, None, Some(&icon), &cover),
                4 => media_tile(&mut ui, Some(&cover), Some(&icon), &icon),
                5 => ui.thumbnail(8.5, 7., 30., 8., &cover),
                6 => media_tile(&mut ui, Some(&art), None, &cover),
                7 => media_tile(&mut ui, None, None, &cover),
                _ => unreachable!(),
            }
            ui.text(46., 0., 167., 44., "Серия 3", 13.1, 0xffffffff, 600);
            let layer = r
                .texture_for(ui, 0., &mut Editor::default(), Some(p))
                .unwrap();
            r.begin();
            r.backdrop(p, INK);
            r.composite(&layer.bmp, p, 1.).unwrap();
            r.finish().unwrap();
            r.surface.pixels().to_vec()
        };
        let before = draw(0);
        let after = draw(1);
        let reference = draw(2);
        let errors = |data: &[u8]| {
            data.iter()
                .zip(&reference)
                .map(|(a, b)| a.abs_diff(*b) as u64)
                .sum::<u64>()
        };
        let was = errors(&before);
        let fallback = errors(&draw(6));
        let cached = Instant::now();
        for _ in 0..10 {
            let _ = draw(1);
        }
        println!(
            "dpi={dpi} before_abs_error={was} after_abs_error={} fallback={fallback} cached={}us",
            errors(&after),
            cached.elapsed().as_micros() / 10
        );
        assert!(was > 0);
        assert_eq!(errors(&after), 0);
        assert_eq!(errors(&draw(3)), 0);
        assert!(
            fallback < was,
            "even an unassociated cover must stay smooth"
        );
        assert!(draw(7) == draw(5));
        assert!(draw(4) == draw(5) && draw(4) != after);
        let pixels = [before, after].concat();
        let width = r.surface.size.cx;
        let height = 2 * r.surface.size.cy;
        let mut raw = Vec::new();
        raw.extend(b"BM");
        raw.extend((54 + pixels.len() as u32).to_le_bytes());
        raw.extend([0; 4]);
        raw.extend(54u32.to_le_bytes());
        raw.extend(40u32.to_le_bytes());
        raw.extend(width.to_le_bytes());
        raw.extend((-height).to_le_bytes());
        raw.extend([1, 0, 32, 0]);
        raw.extend([0; 24]);
        raw.extend(&pixels);

        std::fs::write(
            root.join(format!("media-{}.bmp", (100. * dpi) as usize)),
            raw,
        )
        .unwrap();
    }
}
