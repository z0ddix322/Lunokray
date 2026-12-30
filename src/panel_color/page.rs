//! Contrast for expanded pages. The recording order tells us whether a
//! label is on the page itself, a translucent card, or an opaque control.
use super::{Paint, light, menu::readable};
use crate::ui::{CARD, Draw, FieldInk, GREY, INK, Rect, Ui, WHITE};

impl Paint {
    pub(crate) fn page(self, ui: &mut Ui) {
        let (dark, shadow) = self.ink_style();
        let mut surface = Vec::<(Rect, Option<bool>)>::new();
        let mut out = Vec::with_capacity(ui.ops.len() + 16);
        let accent = readable(ui.accent, self.rgb, if dark { INK } else { WHITE }, 3.);
        for mut op in std::mem::take(&mut ui.ops) {
            match &mut op {
                // A page-colour layer would overwrite the user's selected
                // material. Photos and album artwork remain separate draws.
                Draw::Box(r, ..) | Draw::Gradient(r, ..)
                    if r.x < 0. && r.y < 0. && r.x + r.w >= ui.width && r.y + r.h >= ui.height =>
                {
                    continue;
                }
                Draw::Box(r, _, c) if *c == CARD && r.w >= 24. && r.h >= 24. => {
                    *c = if dark { 0x13000000 } else { 0x15ffffff };
                }
                Draw::Box(r, _, c) if *c >> 24 >= 174 && r.w >= 8. && r.h >= 8. => {
                    surface.push((*r, Some(light(*c))));
                }
                Draw::Gradient(r, _, top, bottom) if *top >> 24 >= 174 && *bottom >> 24 >= 174 => {
                    let a = light(*top);
                    surface.push((*r, (a == light(*bottom)).then_some(a)));
                }
                Draw::Art(r, ..) | Draw::Underlay(r, ..) => surface.push((*r, None)),
                Draw::Box(_, _, c) | Draw::Highlight(_, _, c)
                    if dark
                        && matches!(
                            *c,
                            0x18ffffff
                                | 0x2dffffff
                                | 0x20ffffff
                                | 0x0dffffff
                                | 0x35ffffff
                                | 0x33ffffff
                        ) =>
                {
                    *c = (*c & 0xff00_0000) | (INK & 0x00ff_ffff);
                }
                Draw::Field(r, _, _, _, _, colors) => {
                    let below = surface
                        .iter()
                        .rev()
                        .find(|(rect, _)| rect.contains(r.x + 3., r.y + r.h * 0.5))
                        .and_then(|(_, v)| *v);
                    let use_dark = below.unwrap_or(dark);
                    if shadow && below.is_none() {
                        out.push(Draw::Box(
                            Rect::new(r.x - 3., r.y, r.w + 6., r.h),
                            9.,
                            if use_dark { 0x60ffffff } else { 0x77000000 },
                        ));
                    }
                    *colors = Some(FieldInk {
                        text: if use_dark { INK } else { WHITE },
                        placeholder: if use_dark { 0xff393944 } else { 0xffc5c6d3 },
                        caret: match below {
                            Some(true) => INK,
                            Some(false) => WHITE,
                            None => accent,
                        },
                    });
                }
                Draw::Text(r, s, size, c, weight, center, icon) => {
                    let x = if *center {
                        r.x + r.w * 0.5
                    } else {
                        r.x + r.w.min(*size) * 0.45
                    };
                    let y = r.y + r.h * 0.5;
                    let here = surface
                        .iter()
                        .rev()
                        .find(|(rect, _)| rect.contains(x, y))
                        .map(|(_, v)| *v);
                    let primary = matches!(*c, WHITE | 0xffffffff | 0xfffaf9ff);
                    let secondary = matches!(
                        *c,
                        GREY | 0xffa5a5b0
                            | 0xffc5c6d3
                            | 0xffc6c3cc
                            | 0xffcdcdd5
                            | 0xff9999a5
                            | 0xff9e9faa
                    );
                    if here.is_none() {
                        if primary || secondary {
                            if dark {
                                *c = if primary { INK } else { 0xff393944 };
                            } else if shadow {
                                *c = WHITE;
                            }
                        } else if *c == ui.accent && self.transparency < 58 {
                            *c = accent;
                        }
                        if shadow && (primary || secondary || *c == accent || *c == ui.accent) {
                            let mut edge = *r;
                            edge.y += 1.;
                            out.push(Draw::Text(
                                edge,
                                s.clone(),
                                *size,
                                if dark { 0x94ffffff } else { 0xdd000000 },
                                *weight,
                                *center,
                                *icon,
                            ));
                        }
                    } else if here == Some(Some(true)) && (primary || secondary) {
                        *c = if primary { INK } else { 0xff393944 };
                    }
                }
                _ => {}
            }
            out.push(op);
        }
        ui.ops = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_field_and_placeholder_remain_readable_over_light_glass_and_dark_cards() {
        let mut ui = Ui::new(380., 500., 0xffdee5fa);
        ui.field("search", 10., 5., 320., 38., "Luna", "Search", false);
        ui.rect(0., 53., 360., 54., 12., INK);
        ui.field("other", 10., 60., 320., 38., "", "Search", false);
        Paint {
            rgb: 0xffffff,
            transparency: 20,
        }
        .page(&mut ui);
        let Draw::Field(.., Some(a)) = ui.ops[0] else {
            panic!("missing field style")
        };
        let Draw::Field(.., Some(b)) = ui.ops[2] else {
            panic!("missing card style")
        };
        assert_eq!(a.text, INK);
        assert!(!light(a.placeholder));
        assert!(!light(a.caret) || a.caret != ui.accent);
        assert_eq!(b.text, WHITE);
        assert!(light(b.placeholder));
        assert_eq!(ui.hits.len(), 2);
    }
    #[test]
    fn text_keeps_contrast_on_both_the_page_and_an_opaque_button() {
        let mut ui = Ui::new(380., 500., 0xffdee5fa);
        ui.rect(-16., -16., 412., 532., 0., INK);
        ui.rect(0., 0., 380., 100., 18., CARD);
        ui.text(12., 3., 250., 40., "Page", 14., WHITE, 500);
        ui.rect(8., 50., 340., 40., 12., INK);
        ui.text(12., 50., 250., 40., "Button", 14., WHITE, 500);
        ui.button("ok", 8., 50., 340., 40., 12., "");
        Paint {
            rgb: 0xffffff,
            transparency: 20,
        }
        .page(&mut ui);
        assert!(matches!(ui.ops[0], Draw::Box(_, _, 0x13000000)));
        assert!(matches!(ui.ops[1], Draw::Text(_, _, _, INK, ..)));
        assert!(matches!(ui.ops[3], Draw::Text(_, _, _, WHITE, ..)));
        assert_eq!(ui.hits[0].id, "ok");
    }
}
