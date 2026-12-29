use super::*;

#[test]
fn preview_and_hotspots_cover_all_roles() {
    for size in [24, 32, 40, 48, 64, 96] {
        let mut seen = Vec::new();
        for (index, kind) in ALL.into_iter().enumerate() {
            assert_eq!(role(&format!("pointer:{index}"), false), kind);
            let image = art::render(kind, size, 0);
            let (x, y) = kind.hotspot(size);
            assert!(x < size && y < size);
            assert_eq!(image.bgra.len(), (size * size * 4) as usize);
            let mut opaque = 0;
            let mut transparent = 0;
            for pixel in image.bgra.as_chunks::<4>().0 {
                assert!(pixel[..3].iter().all(|&c| c <= pixel[3]));
                opaque += usize::from(pixel[3] == 255);
                transparent += usize::from(pixel[3] == 0);
            }
            assert!(opaque > 10 && transparent > image.bgra.len() / 16);
            assert!(!seen.contains(&image), "duplicate {kind:?}");
            seen.push(image);
        }
        assert_eq!(seen.len(), 17);
    }
}

#[test]
fn animation_is_periodic_and_does_not_move_the_hotspot() {
    for kind in [Kind::Working, Kind::Wait] {
        let first = art::render(kind, 48, 0);
        assert!(art::render(kind, 48, FRAMES) == first);
        for frame in 1..FRAMES {
            assert!(art::render(kind, 48, frame) != first);
        }
    }
}

#[test]
fn interactive_roles_and_nonclient_edges() {
    assert_eq!(role("p:edit", false), Kind::Text);
    assert_eq!(role("m:volume", false), Kind::Horizontal);
    assert_eq!(role("a:t:1", false), Kind::Link);
    assert_eq!(role("a:t:1", true), Kind::Move);
    assert_eq!(role("pointer:17", false), Kind::Link);
    assert_eq!(hit_role(HTBOTTOMLEFT, Kind::Link), Some(Kind::NeSw));
    assert_eq!(hit_role(HTTOPLEFT, Kind::Link), Some(Kind::NwSe));
    assert_eq!(hit_role(HTCLIENT, Kind::Pen), Some(Kind::Pen));
    assert_eq!(hit_role(HTNOWHERE, Kind::Pen), None);
}

#[test]
fn transparent_gallery_uses_the_same_pixels_as_the_cursors() {
    let image = gallery(80);
    assert_eq!((image.w, image.h), (720, 160));
    for (index, kind) in ALL.into_iter().enumerate() {
        let cursor = art::render(kind, 64, 0);
        let x = 8 + index % 9 * 80 + (index / 9) * 40;
        let y = 8 + index / 9 * 80;
        for (dy, src) in cursor.bgra.as_chunks::<{ 64 * 4 }>().0.iter().enumerate() {
            let start = ((y + dy) * 720 + x) * 4;
            assert_eq!(&image.bgra[start..start + src.len()], src);
        }
    }
}

#[test]
#[ignore = "set LUNOKRAY_POINTER_DIR to export the transparent 1152 × 256 premultiplied BGRA gallery"]
fn export_gallery() {
    let directory = std::path::PathBuf::from(std::env::var_os("LUNOKRAY_POINTER_DIR").unwrap());
    assert!(directory.is_absolute());
    std::fs::create_dir_all(&directory).unwrap();
    let image = gallery(128);
    assert_eq!((image.w, image.h), (1152, 256));
    std::fs::write(directory.join("pointers.bgra"), image.bgra.as_ref()).unwrap();
}
