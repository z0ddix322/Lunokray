//! Independent of the monitor's DPI. Keep the editor at a fixed location
//! above the complete row while the user moves the very controls that resize it.
use crate::{
    bar::Bar,
    config::Config,
    i18n::pick,
    layout::{APPS, HEIGHT, MARGIN, N, Place},
    ui::{Event, Kind},
};
use serde::{Deserialize, Serialize};
mod view;

pub(crate) const BODY: (f32, f32) = (408., 474.);
pub(crate) const MAX_BOTTOM: u8 = 24;
const TRACK: f32 = 299.;
const END: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Sizes {
    pub panel: u8,
    pub icon: u8,
    pub spacing: u8,
    pub gap: u8,
    pub menus: u8,
}
impl Default for Sizes {
    fn default() -> Self {
        Self {
            panel: 100,
            icon: 26,
            spacing: 11,
            gap: 7,
            menus: 100,
        }
    }
}
impl Sizes {
    pub(crate) fn validate(&mut self) {
        self.panel = self.panel.clamp(75, 150);
        self.icon = self.icon.clamp(18, 32);
        self.spacing = self.spacing.clamp(5, 20);
        self.gap = self.gap.clamp(3, 22);
        self.menus = self.menus.clamp(80, 125);
    }
    pub(crate) fn scale(self, islands: bool, _reserve: f32) -> f32 {
        // The work area follows the strip. Feeding that measurement back
        // into layout would make the bar grow on each WM_SETTINGCHANGE.
        let base: f32 = if islands { 0.83 } else { 1. };
        base * self.panel as f32 / 100.
    }
    pub(crate) fn menu_scale(self) -> f32 {
        self.menus as f32 / 100.
    }
    fn min_spacing(self) -> u8 {
        5.max(28u8.saturating_sub(self.icon))
    }
    pub(crate) fn icon_step(self) -> f32 {
        f32::from(self.icon) + f32::from(self.spacing.max(self.min_spacing()))
    }
}
impl Config {
    pub(crate) fn strip_height(&self, reserve: f32) -> f32 {
        (HEIGHT * self.sizes.scale(self.islands, reserve)).round()
    }
    pub(crate) fn clearance(&self) -> f32 {
        self.strip_height(0.) + self.bottom + 8.
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Snapshot {
    sizes: Sizes,
    bottom: f32,
}
impl Snapshot {
    fn get(cfg: &Config) -> Self {
        Self {
            sizes: cfg.sizes,
            bottom: cfg.bottom,
        }
    }
    fn apply(self, cfg: &mut Config) {
        cfg.sizes = self.sizes;
        cfg.bottom = self.bottom;
    }
    fn preset(i: usize) -> Self {
        let sizes = match i {
            0 => Sizes {
                panel: 90,
                icon: 24,
                spacing: 9,
                gap: 5,
                menus: 95,
            },
            2 => Sizes {
                panel: 125,
                icon: 29,
                spacing: 12,
                gap: 10,
                menus: 110,
            },
            _ => Sizes::default(),
        };
        Self {
            sizes,
            bottom: if i == 2 { 7. } else { 4. },
        }
    }
}
#[derive(Default)]
pub(crate) struct Editor {
    initial: Option<Snapshot>,
    drag: Option<Snapshot>,
    focus: Option<usize>,
}
impl Editor {
    pub(crate) fn open(&mut self, cfg: &Config) {
        *self = Self {
            initial: Some(Snapshot::get(cfg)),
            ..Default::default()
        };
    }
}

#[derive(Clone, Copy, Debug)]
enum Control {
    Panel,
    Icon,
    Spacing,
    Gap,
    Bottom,
    Menus,
}
const ROWS: [Control; 6] = [
    Control::Panel,
    Control::Icon,
    Control::Spacing,
    Control::Gap,
    Control::Bottom,
    Control::Menus,
];
impl Control {
    fn name(self) -> &'static str {
        match self {
            Self::Panel => pick("Масштаб панели", "Bar scale", "任务栏缩放"),
            Self::Icon => pick("Размер значков", "Icon size", "图标大小"),
            Self::Spacing => pick("Между значками", "Icon spacing", "图标间距"),
            Self::Gap => pick("Между блоками", "Section spacing", "分区间距"),
            Self::Bottom => pick("От края экрана", "Edge margin", "屏幕边距"),
            Self::Menus => pick("Масштаб меню", "Menu scale", "菜单缩放"),
        }
    }
    fn range(self, cfg: &Config) -> (u8, u8, u8) {
        match self {
            Self::Panel => (75, 150, 5),
            Self::Icon => (18, 32, 1),
            Self::Spacing => (cfg.sizes.min_spacing(), 20, 1),
            Self::Gap => (3, 22, 1),
            Self::Bottom => (0, MAX_BOTTOM, 1),
            Self::Menus => (80, 125, 5),
        }
    }
    fn get(self, cfg: &Config) -> u8 {
        let s = cfg.sizes;
        match self {
            Self::Panel => s.panel,
            Self::Icon => s.icon,
            Self::Spacing => s.spacing.max(s.min_spacing()),
            Self::Gap => s.gap,
            Self::Bottom => cfg.bottom.round() as u8,
            Self::Menus => s.menus,
        }
    }
    fn set(self, cfg: &mut Config, value: i32) {
        let (lo, hi, _) = self.range(cfg);
        let v = value.clamp(i32::from(lo), i32::from(hi)) as u8;
        match self {
            Self::Panel => cfg.sizes.panel = v,
            Self::Icon => cfg.sizes.icon = v,
            Self::Spacing => cfg.sizes.spacing = v,
            Self::Gap => cfg.sizes.gap = v,
            Self::Bottom => cfg.bottom = f32::from(v),
            Self::Menus => cfg.sizes.menus = v,
        }
    }
    fn nudge(self, cfg: &mut Config, steps: i32) {
        let (_, _, step) = self.range(cfg);
        self.set(
            cfg,
            i32::from(self.get(cfg)) + steps.clamp(-20, 20) * i32::from(step),
        );
    }
    fn track(self, cfg: &mut Config, x: f32) {
        let (lo, hi, step) = self.range(cfg);
        let t = ((x - END) / (TRACK - 2. * END)).clamp(0., 1.);
        let ticks = (hi - lo) / step;
        self.set(
            cfg,
            lo as i32 + (t * ticks as f32).round() as i32 * step as i32,
        );
    }
}

pub(crate) fn place((w, h): (f32, f32), dpi: f32, (upper, lower): (bool, bool)) -> Place {
    let width = BODY.0 + MARGIN * 2.;
    let height = BODY.1 + MARGIN * 2.;
    // Reserve fixed margins on occupied edges. Neither a layout change nor
    // pointer travel on a slider should move the editor under the user's hand.
    let clearance = 1.5 * HEIGHT + MAX_BOTTOM as f32 + 11.;
    let y = if upper { clearance } else { 9. };
    let limit = (h - if lower { clearance } else { 9. }).max(1.);
    let z = ((limit - y).max(1.) / height)
        .min((w - 18.).max(1.) / width)
        .min(1.);
    Place {
        x: (w - width * z) / 2.,
        bottom: if upper && !lower {
            y + height * z
        } else {
            limit
        },
        w: width * z,
        h: height * z,
        r: 24. * z,
        alpha: 1.,
    }
    .aligned(dpi)
}

impl Bar {
    pub(crate) fn strip_inset(&self) -> f32 {
        self.cfg.bottom + self.cfg.strip_height(self.screen.reserved)
    }
    pub(crate) fn sync_sizes(&mut self) {
        let sizes = self.cfg.sizes;
        self.apps.set_dock_sizes(sizes.icon, sizes.spacing);
        self.apps.set_dock_lens(self.cfg.dock.lens);
        if !self.safe {
            crate::desktop_menu::set_clearance(
                self.cfg.clearance(),
                self.cfg.arrangement.edges(
                    self.cfg.music,
                    self.cfg.islands,
                    self.devices.state.portable,
                ),
            );
            crate::desktop_menu::set_spring(self.cfg.spring_enabled());
            self.sync_context_style();
        }
    }
    fn update_sizes(&mut self, before: Snapshot, save: bool) {
        if before != Snapshot::get(&self.cfg) {
            self.sync_sizes();
            self.dirty(APPS);
            self.reposition(0, false);
        }
        self.dirty(N);
        if save && !self.safe && self.cfg.save(&self.data).is_err() {
            self.toast("Не удалось сохранить настройки");
        }
    }
    pub(crate) fn cancel_size_drag(&mut self) {
        if let Some(restore) = self.sizing.drag.take() {
            let before = Snapshot::get(&self.cfg);
            restore.apply(&mut self.cfg);
            self.update_sizes(before, false);
        }
    }
    pub(crate) fn sizing_event(&mut self, e: &Event) -> bool {
        let Some(id) = e.id.strip_prefix("size:") else {
            return false;
        };
        if id == "done" && e.kind == Kind::Click {
            self.close(true);
            return true;
        }
        let before = Snapshot::get(&self.cfg);
        if id == "undo" && e.kind == Kind::Click {
            if let Some(initial) = self.sizing.initial {
                initial.apply(&mut self.cfg);
            }
            self.sizing.focus = None;
            self.update_sizes(before, before != Snapshot::get(&self.cfg));
            return true;
        }
        let Some((action, index)) = id.split_once(':') else {
            return true;
        };
        let Ok(i) = index.parse::<usize>() else {
            return true;
        };
        if action == "preset" && i < 3 && e.kind == Kind::Click {
            Snapshot::preset(i).apply(&mut self.cfg);
            self.sizing.focus = None;
            self.update_sizes(before, before != Snapshot::get(&self.cfg));
            return true;
        }
        let Some(&row) = ROWS.get(i) else { return true };
        let save = match (&e.kind, action) {
            (Kind::Down, "track") => {
                self.sizing.drag = Some(before);
                row.track(&mut self.cfg, e.x);
                false
            }
            (Kind::Drag | Kind::Up, "track") if self.sizing.drag.is_some() => {
                row.track(&mut self.cfg, e.x);
                if e.kind == Kind::Up {
                    self.sizing.drag.take() != Some(Snapshot::get(&self.cfg))
                } else {
                    false
                }
            }
            _ if self.sizing.drag.is_some() => return true,
            (Kind::Click, "less" | "more") => {
                row.nudge(&mut self.cfg, if action == "less" { -1 } else { 1 });
                before != Snapshot::get(&self.cfg)
            }
            (Kind::Wheel(steps), _) => {
                row.nudge(&mut self.cfg, *steps);
                before != Snapshot::get(&self.cfg)
            }
            _ => return true,
        };
        self.sizing.focus = Some(i);
        self.update_sizes(before, save);
        true
    }
    pub(crate) fn sizing_key(&mut self, key: u32, shift: bool) -> bool {
        if self.press.is_some() || !matches!(key, 9 | 13 | 35..=40) {
            return false;
        }
        if key == 13 {
            self.close(true);
            return true;
        }
        let count = ROWS.len();
        if matches!(key, 9 | 38 | 40) {
            let backwards = key == 38 || (key == 9 && shift);
            self.sizing.focus = Some(if backwards {
                (self.sizing.focus.unwrap_or(0) + count - 1) % count
            } else {
                (self.sizing.focus.unwrap_or(count - 1) + 1) % count
            });
            self.dirty(N);
            return true;
        }
        let index = self.sizing.focus.unwrap_or(0);
        self.sizing.focus = Some(index);
        let before = Snapshot::get(&self.cfg);
        let row = ROWS[index];
        match key {
            35 => row.set(&mut self.cfg, 255),
            36 => row.set(&mut self.cfg, 0),
            37 => row.nudge(&mut self.cfg, -1),
            39 => row.nudge(&mut self.cfg, 1),
            _ => return false,
        }
        self.update_sizes(before, before != Snapshot::get(&self.cfg));
        true
    }
}
#[cfg(test)]
mod tests;
