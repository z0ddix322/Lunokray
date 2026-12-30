//! Rolling, in-memory geometry counters. No titles, queries, key codes, paths or media.
use crate::{
    bar::Bar,
    layout::{Place, Row},
    shell::{self, Screen},
};
use serde::Serialize;
use std::{collections::VecDeque, fs, time::Instant};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

#[derive(Default, Serialize)]
pub struct Run {
    pub from: String,
    pub to: String,
    pub frames: u32,
    pub first_px: f32,
    pub drift_px: f32,
    pub edge_px: f32,
    pub move_count: u32,
    pub max_gap_ms: f32,
    pub elapsed_ms: f32,
    pub finished: bool,
    #[serde(skip)]
    pub previous: Option<Instant>,
    #[serde(skip)]
    pub started: Option<Instant>,
    #[serde(skip)]
    pub opener: Row,
}
#[derive(Default, Serialize)]
pub struct Stats {
    pub transitions: u32,
    pub recent: VecDeque<Run>,
}
fn distance(a: Place, b: Place) -> f32 {
    (a.x - b.x)
        .abs()
        .max((a.w - b.w).abs())
        .max((a.bottom - b.bottom).abs())
        .max((a.h - b.h).abs())
}
impl Stats {
    pub fn start(&mut self, was: &str, id: &str, row: Row) {
        self.transitions += 1;
        if self.recent.len() >= 32 {
            self.recent.pop_front();
        }
        self.recent.push_back(Run {
            from: was.into(),
            to: id.into(),
            opener: row,
            ..Default::default()
        });
    }
    pub fn frame(&mut self, now: Instant, progress: f32, row: Row, hwnd: HWND, screen: &Screen) {
        let Some(r) = self.recent.back_mut() else {
            return;
        };
        if r.finished {
            return;
        }
        if let Some(last) = r.previous {
            r.max_gap_ms = r
                .max_gap_ms
                .max(now.saturating_duration_since(last).as_secs_f32() * 1000.);
        }
        if let Some(st) = r.started {
            r.elapsed_ms = now.saturating_duration_since(st).as_secs_f32() * 1000.;
        } else {
            r.started = Some(now);
        }
        r.previous = Some(now);
        let (sw, sh) = screen.logical();
        for (i, p) in row.iter().enumerate() {
            if r.frames == 0 && progress < 1. {
                r.first_px = r.first_px.max(distance(*p, r.opener[i]) * screen.dpi);
            }
            if p.alpha < 0.7 {
                continue;
            }
            let initial = r.opener[i];
            let anchored_top = initial.rect().y < sh - initial.bottom;
            let drift = if anchored_top {
                p.rect().y - initial.rect().y
            } else {
                p.bottom - initial.bottom
            };
            r.drift_px = r.drift_px.max(drift.abs() * screen.dpi);
            let edge = (-p.x)
                .max(-p.rect().y)
                .max(p.x + p.w - sw)
                .max(p.bottom - sh);
            r.edge_px = r.edge_px.max(edge * screen.dpi);
        }
        let mut b = RECT::default();
        if !hwnd.is_invalid()
            && unsafe { GetWindowRect(hwnd, &mut b) }.is_ok()
            && (b.right - b.left, b.bottom - b.top, b.left, b.top) != screen.canvas()
        {
            r.move_count += 1;
        }
        r.frames += 1;
        r.finished = progress >= 1.;
    }
}
impl Bar {
    pub fn health(&self) {
        let (w, h, x, y) = self.screen.canvas();
        let pixels = self.renderer.surface.pixels();
        let px = |xx: i32, yy: i32| -> u8 {
            if xx < 0 || yy < 0 || xx >= w || yy >= h {
                return 0;
            }
            pixels
                .get(((xx + w * yy) * 4 + 3) as usize)
                .copied()
                .unwrap_or(0)
        };
        let mut rects = Vec::new();
        let mut solid = true;
        for (i, p) in self.shown.iter().enumerate() {
            if p.alpha < 0.7 {
                continue;
            }
            let mut q = p.rect();
            q.y += if self.cfg.arrangement.top[i] {
                -self.visibility.presented
            } else {
                self.visibility.presented
            };
            let scale = self.screen.dpi;
            let (l, t, ww, hh) = (
                (q.x * scale).round() as i32,
                (q.y * scale).round() as i32,
                (q.w * scale).round() as i32,
                (q.h * scale).round() as i32,
            );
            if px(l + ww / 2, t + hh / 2) < if self.cfg.glass { 90 } else { 240 } {
                solid = false
            }
            rects.push((i, l + x, t + y, ww, hh));
        }
        let (owner, native) = shell::shell_state();
        let visible = unsafe { IsWindowVisible(self.hwnd).as_bool() };
        let displays=self.displays.iter().map(|(h,s)|{
            let handle=HWND(*h as _);
            let idle=self.idle_for(*s);
            let (maximized,aligned)=shell::work_area::report(handle);
            let mut r=RECT::default();
            let placed=unsafe{GetWindowRect(handle,&mut r)}.is_ok()
                && (r.right-r.left,r.bottom-r.top,r.left,r.top)==s.canvas();
            serde_json::json!({"Bounds":[s.left,s.top,s.width,s.height],"Dpi":s.dpi,
                "ReservedPx":(s.reserved*s.dpi).round() as i32,
                "RequestedPx":shell::work_area::requested(handle),
                "ReservedTopPx":shell::work_area::top_depth(handle),
                "WorkTopPx":(s.reserved_top*s.dpi).round() as i32,
                "RequestedTopPx":shell::work_area::requested_top(handle),
                "CalculatedTopPx":idle.depth(*s,self.cfg.overlay_windows||self.cfg.auto_hide,true),
                "Maximized":maximized,"Aligned":aligned,
                "CalculatedPx":idle.work_depth(*s,self.cfg.overlay_windows||self.cfg.auto_hide),
                "Active":handle==self.hwnd,"Placed":placed,"Shown":unsafe{IsWindowVisible(handle).as_bool()},
                "Fullscreen":!self.safe && s.covered_fullscreen()})
        }).collect::<Vec<_>>();
        let (icons, ready, large) = self.apps.icon_counts();
        let mut document = serde_json::json!({
            "Displays":displays,"SystemTrays":shell::tray_states(),
            "Time":chrono::Local::now().to_rfc3339(),"Version":env!("CARGO_PKG_VERSION"),"Runtime":"Rust",
            "PID":std::process::id(),"Guard":self.guard.as_ref().map(|g|g.id()),"AtLogon":self.auto,
            "Bounds":[x,y,w,h],"Content":rects,"WindowVisible":visible&&self.visible,"Panel":self.page,
            "KeyboardFocus":unsafe{GetForegroundWindow()==self.hwnd},
            "FieldFocus":unsafe{windows::Win32::UI::Input::KeyboardAndMouse::GetFocus()==self.hwnd},
            "CanReturn":self.previous_window.is_some(),"Start":self.keys.as_ref().is_some_and(|k|k.active()),
            "Shortcuts":self.keys.as_ref().map(|k|k.labels),"HitTest":solid,
            "FreeEdges":(0..w).all(|i|px(i,0)==0&&px(i,h-1)==0)&&(0..h).all(|i|px(0,i)==0&&px(w-1,i)==0),
            "Tray":{"Owner":owner,"Visible":native},"Animation":self.stats,"Frames":self.frame_count,"Partial":self.small_frames,
            "Audio":self.sound.available(),"Playing":self.sound.playing(),"Dpi":self.screen.dpi,
            "BrowserPlayers":self.pip.count(),"BrowserQuick":self.pip.quick().is_some(),
            "BrowserArt":self.pip.has_art(),"LivePreview":self.pip.live(),
            "BrowserMini":self.pip.quick().is_some_and(|p|p.mini.is_some()),
            "EpisodeToolbar":self.mini_bar.visible(),"EpisodeBusy":self.episode_pending.is_some(),
            "TrayItems":self.tray.items.len(),"TrayImages":self.tray.items.iter().filter(|e|e.icon.is_some()).count(),
            "Outputs":self.routing.devices.len(),"CurrentOutputs":self.routing.devices.iter().filter(|e|e.current).count(),
            "WindowCards":self.peek.as_ref().map_or(0,|p|p.shown()),"WindowThumbnails":self.peek.as_ref().map_or(0,|p|p.live()),
            "GuardReady":self.ready_tray,"Uptime":self.session.elapsed().as_secs()
        });
        document["Visibility"] = serde_json::json!({"AutoHide":self.cfg.auto_hide,"HideInGames":self.cfg.hide_in_games,"Fullscreen":self.visibility.fullscreen,"Sliding":self.visibility.moving(),"Offset":self.visibility.presented});
        document["UiLanguage"] = serde_json::json!(crate::i18n::language().tag());
        document["LanguagePreference"] = serde_json::json!(self.cfg.language.tag());
        document["Islands"] = serde_json::json!(self.cfg.islands);
        document["Dock"] = self.dock_status();
        let (groups, members, open) = self.apps.folder_counts();
        document["Groups"] = serde_json::json!({"Count":groups,"Members":members,"Expanded":open});
        document["HiddenTrayItems"] = serde_json::json!(self.tray.hidden_count());
        let (seen, stable) = self.tray.identity_counts();
        document["TraySnapshot"] = serde_json::json!({"Count":seen,"Persistent":stable});
        document["ClipHistory"] = serde_json::json!(self.cfg.clip_history);
        document["Arrangement"] = serde_json::json!(self.cfg.arrangement);
        document["CenteredPopup"] =
            serde_json::json!(self.center.last.map(|p| [p.x, p.rect().y, p.w, p.h]));
        document["Banners"] = serde_json::json!({"Position":self.cfg.banners.position_name(),"Top":self.cfg.banners.at_top(),"Glow":self.cfg.banners.glow_enabled(),"Seconds":self.cfg.banners.duration()});
        document["OverlayWindows"] = serde_json::json!(self.cfg.overlay_windows);
        let mut idle = self.geometry();
        idle.active = None;
        document["SizeSettings"] = serde_json::json!({
            "Sizes": self.cfg.sizes, "Bottom": self.cfg.bottom,
            "HeightPx": (idle.row()[crate::layout::APPS].h * self.screen.dpi).round() as i32
        });
        let system_width: f32 = idle
            .widths
            .iter()
            .enumerate()
            .filter(|(i, _)| crate::layout::family(*i) == crate::layout::CONTROL)
            .map(|(_, width)| *width)
            .sum();
        document["PanelAppearance"] = serde_json::json!({"PanelColors":self.cfg.panel_colors, "Spring":self.cfg.spring_enabled(), "PowerIndicator":self.cfg.islands && self.devices.state.portable, "SystemWidth":system_width, "Slots":crate::layout::IDS,"Order":self.cfg.order});
        document["DesktopMenu"] =
            serde_json::json!(self.desktop_menu.as_ref().is_some_and(|menu| menu.ready()));
        if let Some(menu) = &self.desktop_menu {
            document["DesktopClicks"] = menu.counts();
            document["PanelAppearance"]["ContextMenu"] = menu.appearance();
        }
        document["CustomPointers"] = serde_json::json!(self.cfg.custom_pointers);
        document["SystemPointers"] = serde_json::json!(self.cfg.system_pointers);
        document["PointerStyle"] = serde_json::json!({
            "State": format!("{:?}", crate::pointers::scheme::status(self.primary_hwnd)),
            "Diagnostic": crate::pointers::scheme::diagnostic(self.primary_hwnd),
            "Palette": self.cfg.pointer_style.palette,
            "Scale": self.cfg.pointer_style.scale,
            "AnimatedInPanel": self.cfg.pointer_style.animated && self.cfg.motion,
        });
        document["WorkspaceShortcuts"] =
            serde_json::json!((1..=9).filter(|&n| self.spaces.configured(n)).count());
        document["Glass"] = serde_json::json!({"Enabled":self.cfg.glass,"Level":self.cfg.glass_level,"Active":self.renderer.glass_active()});
        document["Wallpaper"] = self.wall.report(&self.cfg);
        document["Features"] = serde_json::json!({
            "Theme":self.cfg.themes.name(), "Overrides":self.cfg.themes.overrides(),
            "UseSystemNotifications":self.cfg.windows_notices, "Banners":self.cfg.notice_banners,
            "OnlyLunokray":self.cfg.exclusive_banners,
            "MessageAccess":self.notices.ready(std::time::Instant::now()),
            "MutedSenders":crate::notices::lease::count(self.primary_hwnd).unwrap_or_default(),
            "BannerGuard":crate::notices::lease::count(self.primary_hwnd).is_some(),
            "Motion":self.cfg.motion, "Calm":self.cfg.calm,"Spring":self.cfg.spring, "WindowTransition":self.apps.window_fx.running(),
            "AudioTab":if self.routing.flow==crate::outputs::Flow::Input{"Input"}else{"Output"},
            "BrightnessAvailable":self.devices.state.brightness.is_some(),
            "WindowPreview":self.peek.as_ref().is_some_and(|p| p.large_visible()),
            "IconDrag":self.apps.drag_active()
        });
        let (pinned, windows, complete) = self.apps.pin_status();
        document["Pins"] = serde_json::json!({"Pinned":pinned,"Windows":windows,
            "Complete":complete,"DropTargets":self.drop_targets});
        document["DockIcons"] =
            serde_json::json!({"Total":icons,"Ready":ready,"LargeOrVector":large});
        if let Ok(bytes) = serde_json::to_vec_pretty(&document) {
            let path = self.data.join("health.tmp");
            if fs::write(&path, bytes).is_ok() {
                let _ = fs::rename(path, self.data.join("health.json"));
            }
        }
    }
}
