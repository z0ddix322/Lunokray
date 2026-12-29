use super::*;
use crate::{
    ui::{CARD, GREY, INK, Ui, WHITE},
    views,
};

impl Bar {
    pub(crate) fn draw_sizes(&self, ui: &mut Ui) {
        views::header(
            ui,
            pick("Размеры и отступы", "Size and spacing", "大小与间距"),
            "s:look",
        );
        let value = Snapshot::get(&self.cfg);
        let labels = pick(
            ["Компактно", "Стандарт", "Крупно"],
            ["Compact", "Default", "Large"],
            ["紧凑", "默认", "大号"],
        );
        ui.rect(0., 43., BODY.0, 42., 15., CARD);
        for (i, label) in labels.into_iter().enumerate() {
            let x = 4. + 134. * i as f32;
            let selected = value == Snapshot::preset(i);
            if selected {
                ui.rect(x, 47., 132., 34., 12., ui.accent);
            }
            ui.raw_button(&format!("size:preset:{i}"), x, 47., 132., 34., 12., "");
            ui.raw_center(
                x,
                47.,
                132.,
                34.,
                label,
                13.4,
                if selected { INK } else { WHITE },
                600,
            );
        }
        let h = self.motion.to[APPS].h;
        let px = (h * self.screen.dpi).round() as u32;
        let fitted = h + 1. < self.cfg.strip_height(self.screen.reserved);
        ui.rect(0., 94., BODY.0, 328., 19., CARD);
        for (i, control) in ROWS.into_iter().enumerate() {
            let y = 98. + i as f32 * 53.;
            let current = control.get(&self.cfg);
            let (low, high, _) = control.range(&self.cfg);
            let accent = ui.accent;
            let colored = self.sizing.focus == Some(i);
            let id = format!("size:track:{i}");
            let hot = ui.pressed == id || ui.hover == id;
            let unit = pick("px", "px", "像素");
            let display = match control {
                Control::Panel => format!("{current}%   ·   {px} {unit}"),
                Control::Menus => format!("{current}%"),
                _ => current.to_string(),
            };
            // The whole row responds to the wheel. Narrower targets on top
            // handle an exact click, a drag or one step in either direction.
            ui.raw_hit(&format!("size:row:{i}"), 4., y, 400., 53., "");
            ui.raw_text(16., y, 232., 24., control.name(), 13.6, WHITE, 500);
            let width = if matches!(control, Control::Panel) {
                114.
            } else {
                52.
            };
            ui.raw_center(394. - width, y, width, 24., &display, 13., accent, 650);

            let mid = y + 37.;
            let start = (BODY.0 - TRACK) * 0.5;
            let x = start + END;
            let width = TRACK - 2. * END;
            let t = f32::from(current - low) / f32::from(high - low);
            let knob = x + t * width;
            ui.rect(x, mid - 2., width, 4., 2., 0xff43434f);
            if knob > x {
                ui.rect(x, mid - 2., knob - x, 4., 2., accent);
            }
            ui.raw_hit(&id, start, mid - 14., TRACK, 28., "");
            if hot || colored {
                ui.rect(
                    knob - 11.5,
                    mid - 11.5,
                    23.,
                    23.,
                    11.5,
                    (accent & 0x00ffffff) | 0x3c000000,
                );
            }
            let r = if hot { 8. } else { 6.7 };
            ui.rect(knob - r, mid - r, 2. * r, 2. * r, r, WHITE);
            ui.rect(knob - 3.5, mid - 3.5, 7., 7., 3.5, accent);
            for (verb, glyph, left, enabled) in [
                ("less", "\u{e738}", 11., current > low),
                ("more", "\u{e710}", 360., current < high),
            ] {
                ui.rect(left, mid - 13., 37., 26., 9., 0x10ffffff);
                ui.raw_button(
                    &format!("size:{verb}:{i}"),
                    left,
                    mid - 14.,
                    37.,
                    28.,
                    9.,
                    "",
                );
                ui.icon(
                    left,
                    mid - 14.,
                    37.,
                    28.,
                    glyph,
                    12.,
                    if enabled { WHITE } else { 0xff737383 },
                );
            }
        }
        let reset = self.sizing.initial != Some(value);
        ui.rect(0., 431., 124., 41., 15., CARD);
        ui.raw_button(
            "size:undo",
            0.,
            431.,
            124.,
            41.,
            15.,
            pick(
                "Вернуть размеры при открытии",
                "Restore the sizes you started with",
                "恢复打开时的大小",
            ),
        );
        ui.raw_center(
            0.,
            431.,
            124.,
            41.,
            pick("Как было", "Undo changes", "还原"),
            13.,
            if reset { WHITE } else { GREY },
            550,
        );
        ui.raw_center(
            124.,
            431.,
            160.,
            41.,
            if fitted {
                pick("По ширине экрана", "Fitted to screen", "已适应屏幕宽度")
            } else {
                pick("Для всех экранов", "All displays", "所有显示器")
            },
            12.,
            GREY,
            400,
        );
        ui.rect(284., 431., 124., 41., 15., ui.accent);
        ui.raw_button("size:done", 284., 431., 124., 41., 15., "");
        ui.raw_center(
            284.,
            431.,
            124.,
            41.,
            pick("Готово", "Done", "完成"),
            13.5,
            INK,
            650,
        );
    }
}
