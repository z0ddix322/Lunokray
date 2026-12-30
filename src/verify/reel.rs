//! Optional local walkthrough from actual Lunokray render passes. The host
//! has no HWND, and only the synthetic fixtures are present in its profile.
use super::*;
use crate::{
    edit::Editor,
    graphics::{Layer, Renderer},
    ui::{Image, Ui},
};
use std::{
    io::Write,
    process::{ChildStdin, Command, Stdio},
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
const W: i32 = 1440;
const H: i32 = 810;
const FPS: u32 = 30;
const ACCENT: u32 = 0xffc7b1ff;
const WHITE: u32 = 0xfff8f6ff;

fn place(x: f32, y: f32, w: f32, h: f32) -> Place {
    Place {
        x,
        bottom: y + h,
        w,
        h,
        r: 0.,
        alpha: 1.,
    }
}
fn layer(renderer: &mut Renderer, ui: Ui) -> Layer {
    renderer.texture(ui, 0., &mut Editor::default()).unwrap()
}
fn night() -> Ui {
    let mut scene = Vec::with_capacity(W as usize * H as usize * 4);
    for y in 0..H {
        let v = y as f32 / H as f32;
        for x in 0..W {
            let u = x as f32 / W as f32;
            let moon = ((u - 0.8) * 1.78).hypot(v - 0.32);
            let edge = 1. / (1. + 48. * moon * moon);
            let haze = (u * 2.7 + v * 1.7).sin() * 0.5 + 0.5;
            let mut r = 9. + haze * 7. + edge * 48. + v * 10.;
            let mut g = 12. + haze * 8. + edge * 47. + v * 13.;
            let mut b = 30. + haze * 19. + edge * 96. + v * 20.;
            // Original moonlit ridges. Keep high contrast behind the bar.
            for (position, freq, phase, tint) in [
                (0.524, 5.1, 0., [117., 96., 210.]),
                (0.636, 7.3, 1.1, [90., 60., 161.]),
                (0.742, 6.8, -1.7, [71., 80., 144.]),
                (0.838, 7.6, 1.55, [44., 44., 81.]),
            ] {
                let crest = position
                    + 0.13 * (freq * u + phase).sin()
                    + 0.065 * (3.25 * u + phase * 2.).cos()
                    + 0.155 * (1. - u);
                let d = v - crest;
                if d >= 0. {
                    let lit = (-d * 12.).exp() * (0.1 + 0.9 * u);
                    let rim = (-d * 320.).exp() * 0.45;
                    r = 11. + tint[0] * (lit + rim);
                    g = 15. + tint[1] * (lit + rim);
                    b = 34. + tint[2] * (lit + rim);
                }
            }
            let noise = ((x as u32 * 1973 + y as u32 * 9277).wrapping_mul(2654435761) >> 25) as f32
                / 64.
                - 1.;
            for c in [b, g, r] {
                scene.push((c + noise).round().clamp(0., 255.) as u8)
            }
            scene.push(255);
        }
    }
    let mut ui = Ui::new(W as f32, H as f32, ACCENT);
    ui.image(
        0.,
        0.,
        W as f32,
        H as f32,
        0.,
        &Image::new(W as u32, H as u32, scene),
    );
    let mut state = 9002u32;
    let mut rand = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state as f32 / u32::MAX as f32
    };
    for _ in 0..142 {
        let x = rand() * W as f32;
        let y = rand() * 0.46 * H as f32;
        if x < 388. && y > 100. {
            continue;
        }
        let d = 0.85 + 1.6 * rand();
        ui.rect(
            x,
            y,
            d,
            d,
            d * 0.5,
            (0x20 + (rand() * 113.) as u32) << 24 | 0x00e3dcff,
        );
    }
    ui.gradient(1108., 213., 83., 83., 41.5, 0xfffff5e1, 0xffd5bcf2);
    ui.rect(50., 48., 29., 29., 14.5, 0xffa3e4ff);
    ui.rect(60., 43., 23., 23., 11.5, 0xff161b30);
    ui.raw_text(90., 39., 184., 43., "Lunokray", 24., WHITE, 650);
    ui.raw_text(211., 42., 108., 42., "2.12", 17., ACCENT, 600);
    ui
}
fn caption(part: usize) -> Ui {
    let chapters = crate::i18n::pick(
        [
            (
                "Группы в Dock",
                "Потяните значок на соседний",
                "и подержите полсекунды.",
                "ПКМ меняет состав группы",
            ),
            (
                "«Пуск» и поиск",
                "Меню по центру экрана.",
                "Панель остаётся на месте.",
                "Win открывает «Пуск»",
            ),
            (
                "Два ряда",
                "Выберите для каждого блока",
                "верх или низ экрана.",
                "Вид и поведение → Расположение",
            ),
            (
                "Язык и блоки",
                "Нажмите RU для смены языка.",
                "Потяните к часам и подержите.",
                "Соберите всю панель в один ряд",
            ),
            (
                "Уведомления",
                "Шесть положений на экране,",
                "свечение и время показа.",
                "Проверьте на примере",
            ),
            (
                "Буфер обмена",
                "После выхода остаётся только",
                "закреплённый текст.",
                "Ctrl + Alt + V",
            ),
            (
                "Значки трея",
                "Спрячьте лишнее. ПКМ откроет",
                "меню самого приложения.",
                "Ctrl + H в трее",
            ),
        ],
        [
            (
                "Dock groups",
                "Drag one app onto another.",
                "Hold for half a second.",
                "Right-click to edit the group",
            ),
            (
                "Start and Search",
                "Keep the Dock in reach",
                "as you switch between menus.",
                "Press Win to open Start",
            ),
            (
                "Top or bottom",
                "Put your apps at the bottom",
                "and the clock at the top.",
                "Look and behavior → Panel layout",
            ),
            (
                "Snap together",
                "Click EN to switch layouts.",
                "Drag it onto the clock and hold.",
                "Try Join all for a single bar",
            ),
            (
                "Notifications",
                "Choose from six positions.",
                "Set the glow and duration.",
                "Preview a banner before you decide",
            ),
            (
                "Clipboard",
                "Pin a snippet to keep it.",
                "The rest clears when you quit.",
                "Ctrl + Alt + V",
            ),
            (
                "System tray",
                "Hide icons you rarely use.",
                "Right-click for the app’s menu.",
                "Press Ctrl + H in the tray",
            ),
        ],
        [
            (
                "应用分组",
                "将应用拖到另一个图标上。",
                "停留半秒即可成组。",
                "右键点击可编辑分组",
            ),
            (
                "开始和搜索",
                "菜单在屏幕中央打开，",
                "程序坞仍在原位。",
                "按 Win 键打开开始菜单",
            ),
            (
                "顶部或底部",
                "将应用放在底部，",
                "把时钟移到顶部。",
                "外观与行为 → 面板布局",
            ),
            (
                "组合按钮",
                "点击“中”切换输入法。",
                "将它拖到时钟上并停留片刻。",
                "试试将所有按钮合并为一栏",
            ),
            (
                "通知",
                "有六个位置可选。",
                "调整发光效果和显示时长。",
                "预览通知横幅",
            ),
            (
                "剪贴板",
                "固定常用文本。",
                "其余记录会在退出时清除。",
                "Ctrl + Alt + V",
            ),
            (
                "系统托盘",
                "隐藏不常用的图标。",
                "右键点击可打开应用菜单。",
                "在托盘中按 Ctrl + H",
            ),
        ],
    );
    let (title, line1, line2, hint) = chapters[part];
    let mut ui = Ui::new(340., 247., ACCENT);
    for i in 0..chapters.len() {
        ui.rect(
            0.5 + i as f32 * 32.,
            4.,
            25.,
            3.8,
            1.9,
            if i == part {
                0xff9eeaff
            } else if i < part {
                0xff7977ad
            } else {
                0x36c8cefa
            },
        );
    }
    ui.raw_text(0., 29., 339., 54., title, 37., WHITE, 700);
    ui.raw_text(1., 99., 337., 28., line1, 18., 0xffd9ddf9, 450);
    ui.raw_text(1., 126., 337., 28., line2, 18., 0xffd9ddf9, 450);
    ui.raw_text(1., 181., 338., 30., hint, 16., 0xffa5edf6, 600);
    ui
}
fn pointer() -> Ui {
    let mut ui = Ui::new(52., 52., ACCENT);
    for (d, c) in [
        (40., 0x1586e9ff),
        (28., 0x3886e9ff),
        (17., 0x9910183a),
        (14., 0xfff8fdff),
        (9., 0xff47bceb),
    ] {
        ui.rect(26. - d / 2., 26. - d / 2., d, d, d / 2., c);
    }
    ui
}

struct Guide {
    bar: Bar,
    transparent: bool,
    scene: Renderer,
    night: Layer,
    caption: Layer,
    cursor: Layer,
    mouse: (f32, f32),
    pressed: bool,
    started: u32,
    frames: u32,
    clock: Instant,
    feed: ChildStdin,
    cuts: Vec<u32>,
}
impl Guide {
    fn chapter(&mut self, part: usize) {
        self.caption = layer(&mut self.scene, caption(part));
        self.started = self.frames;
        self.cuts.push(self.frames);
        println!("Chapter {} at frame {}", part + 1, self.frames);
    }
    fn feed(&mut self) {
        let now = self.clock;
        if self.bar.apps.folder_drag_hint() {
            let _ = self.bar.apps.poll();
            self.bar.dirty(APPS);
        }
        let start = self.bar.first_frame.is_some();
        self.bar.render(now).unwrap();
        if start {
            self.clock = self.bar.motion.since.max(now)
        }
        let fg = self.scene.guide_frame(&self.bar.renderer).unwrap();
        let full = place(0., 0., W as f32, H as f32);
        let rt = &self.scene;
        rt.begin();
        if !self.transparent {
            rt.composite(&self.night.bmp, full, 1.).unwrap();
            let slide = (1. - (self.frames - self.started) as f32 / 10.)
                .max(0.)
                .powi(3);
            rt.composite(
                &self.caption.bmp,
                place(50., 275. + slide * 18., 340., 247.),
                1. - slide,
            )
            .unwrap();
        }
        rt.composite(&fg, full, 1.).unwrap();
        let r = if self.pressed { 18. } else { 26. };
        rt.composite(
            &self.cursor.bmp,
            place(self.mouse.0 - r, self.mouse.1 - r, r * 2., r * 2.),
            1.,
        )
        .unwrap();
        rt.finish().unwrap();
        self.feed.write_all(rt.surface.pixels()).unwrap();
        self.clock += Duration::from_secs_f64(1. / FPS as f64);
        self.frames += 1;
    }
    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.feed();
        }
    }
    fn glide(&mut self, end: (f32, f32), steps: u32) {
        let from = self.mouse;
        for i in 1..=steps {
            let d = i as f32 / steps as f32;
            let t = d * d * (3. - 2. * d);
            let x = from.0 + (end.0 - from.0) * t;
            let y = from.1 + (end.1 - from.1) * t;
            self.mouse = (x, y);
            self.bar.mouse_move(x, y);
            self.feed();
        }
    }
    fn aim(&mut self, id: &str) {
        let xy = self
            .bar
            .hit_center(id)
            .unwrap_or_else(|| panic!("no {id} on {}", self.bar.page));
        self.glide(xy, 12);
    }
    fn press(&mut self, button: u32, down: bool) {
        let (x, y) = self.mouse;
        self.pressed = down;
        if down {
            self.bar.mouse_down(x, y, button);
        } else {
            self.bar.mouse_up(x, y, button);
            self.clock = Instant::now();
        }
    }
    fn click(&mut self, id: &str, button: u32, rest: u32) {
        self.aim(id);
        self.press(button, true);
        self.wait(3);
        self.press(button, false);
        self.wait(rest);
    }
    fn page(&mut self, id: &'static str, rest: u32) {
        self.clock = Instant::now();
        if id.is_empty() {
            self.bar.close(false)
        } else {
            self.bar.switch(id)
        }
        self.wait(rest);
    }
}

fn demonstrate(g: &mut Guide) {
    // All coordinates come from the rendered hit regions, including after
    // relayout. No desktop capture, injected hardware input or live clipboard.
    g.chapter(0);
    g.wait(33);
    let icons = icon_points(&g.bar, "a:t:");
    let (_, x, y) = icons[1];
    let (_, to, ty) = icons[4];
    g.glide((x, y), 13);
    g.press(0, true);
    g.glide((to, ty), 16);
    let origin = Instant::now();
    for step in 1..=18 {
        let due = origin + Duration::from_secs_f64(step as f64 / 30.);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        g.feed();
    }
    g.press(0, false);
    g.wait(19);
    assert_eq!(g.bar.apps.folder_counts(), (1, 2, false));
    let folder = "a:t:f1";
    g.click(folder, 0, 26);
    assert!(g.bar.apps.folder_counts().2);
    g.click(folder, 0, 11);
    g.click(folder, 1, 16);
    g.click("a:folder:check:2", 0, 10);
    g.click("a:folder:popup", 0, 12);
    g.click("a:folder:save", 0, 14);
    g.click(folder, 0, 32);
    assert_eq!(g.bar.page, "appmenu");
    g.page("", 14);

    g.chapter(1);
    g.click("s:launcher", 0, 37);
    assert!(g.bar.center.last.is_some());
    g.click("s:search", 0, 33);
    assert_eq!(g.bar.page, "search");
    g.click("s:search", 0, 15);
    assert!(g.bar.page.is_empty());

    g.chapter(2);
    g.page("arrange", 26);
    g.click("arrange:preset:1", 0, 29);
    g.click("arrange:edge:1:0", 0, 25);
    g.click("arrange:edge:1:1", 0, 26);
    assert_eq!(g.bar.cfg.arrangement.top, crate::arrangement::SPLIT);

    g.chapter(3);
    g.click("arrange:preset:0", 0, 15);
    g.page("", 14);
    g.aim("s:lang");
    g.wait(11);
    g.press(0, true);
    g.wait(3);
    g.press(0, false);
    // Stand-in for the changed layout on the disposable preview desktop.
    g.bar.lang = crate::i18n::pick("EN", "FR", "EN").into();
    g.bar.dirty(LANG);
    g.wait(24);
    let at = g.mouse;
    g.press(0, true);
    g.glide((at.0, at.1 - 88.), 12);
    g.press(0, false);
    g.wait(19);
    g.aim("s:lang");
    g.press(0, true);
    let clock = g.bar.shown[DATE];
    g.glide((clock.x + clock.w * 0.32, clock.bottom - clock.h * 0.5), 12);
    let origin = Instant::now();
    g.clock = origin;
    for step in 1..=15 {
        let due = origin + Duration::from_secs_f64(step as f64 / 30.);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        g.feed();
    }
    g.press(0, false);
    g.wait(22);
    assert!(g.bar.cfg.arrangement.groups.linked(LANG, DATE));
    g.page("arrange", 16);
    g.click("arrange:all", 0, 22);
    g.page("", 21);
    g.page("arrange", 14);
    g.click("arrange:apart", 0, 16);
    g.click("arrange:reset", 0, 12);
    g.chapter(4);
    g.click("s:notices", 0, 16);
    g.click("notice:access", 0, 12);
    g.click("notice:appearance", 0, 15);
    g.click("notice:placement:top-right", 0, 15);
    g.click("notice:preview", 0, 62);
    assert!(g.bar.toast.as_ref().is_some_and(|n| n.banner.is_some()));
    g.page("", 15);

    g.chapter(5);
    g.page("clips", 35);
    g.click("clips:pin:6", 0, 18);
    g.click("clips:tab:pins", 0, 40);
    assert!(g.bar.hit_center("clips:copy:6").is_some());
    g.page("", 16);
    g.chapter(6);
    g.page("tray", 27);
    g.click("tray:manage", 0, 18);
    g.click("tray:item:1", 0, 23);
    g.click("tray:manage", 0, 35);
    assert_eq!(g.bar.tray.items.len(), 7);
    g.page("", 14);
    g.glide((956., 477.), 16);
    g.wait(24);
}

#[test]
#[ignore = "write an offline silent guide. Requires a local FFmpeg binary and LUNOKRAY_PREVIEW_DIR"]
fn walkthrough_video() {
    crate::i18n::preview_language();
    let dir = PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").unwrap());
    let encoder = PathBuf::from(std::env::var_os("LUNOKRAY_GUIDE_FFMPEG").unwrap());
    assert!(
        encoder.is_absolute()
            && encoder.is_file()
            && encoder
                .file_name()
                .unwrap()
                .eq_ignore_ascii_case("ffmpeg.exe")
    );
    fs::create_dir(&dir).unwrap();
    let profile = dir.join("scratch");
    fs::create_dir(&profile).unwrap();
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() }
    let transparent = std::env::var("LUNOKRAY_GUIDE_LAYER").as_deref() == Ok("1");
    let scale = match std::env::var("LUNOKRAY_GUIDE_SCALE").as_deref() {
        Ok("2") => 2,
        Ok("3") => 3,
        _ => 1,
    };
    let (width, height) = (W * scale, H * scale);
    let screen = Screen {
        width,
        height,
        dpi: scale as f32,
        reserved: 48.,
        ..Default::default()
    };
    let mut bar = Bar::new(HWND::default(), screen, profile, true, false).unwrap();
    assert!(bar.safe && !bar.review && bar.hwnd.is_invalid() && bar.guard.is_none());
    bar.apps.demo_catalogue();
    bar.cfg.islands = true;
    bar.cfg.motion = true;
    bar.cfg.spring = true;
    bar.cfg.calm = false;
    bar.devices.state.portable = false;
    bar.cfg.sizes.panel = 144;
    bar.cfg.sizes.icon = 28;
    bar.cfg.bottom = 8.;
    bar.cfg.order = default_order();
    bar.lang = crate::i18n::pick("RU", "EN", "中").into();
    bar.sound.preview_music(false);
    bar.sync_sizes();
    bar.reset_screen(screen).unwrap();
    settle(&mut bar).unwrap();
    let mut scene = Renderer::new(width, height, 0, 0, screen.dpi).unwrap();
    let ext = if transparent { "mov" } else { "mp4" };
    let path = dir.join(format!(
        "Lunokray-2.12-{}.{ext}",
        crate::i18n::language().tag()
    ));
    let mut command = Command::new(encoder);
    command.args([
        "-v",
        "error",
        "-nostdin",
        "-n",
        "-f",
        "rawvideo",
        "-pixel_format",
        "bgra",
        "-video_size",
        &format!("{width}x{height}"),
        "-framerate",
        &FPS.to_string(),
        "-i",
        "pipe:0",
        "-an",
        "-filter_threads",
        "1",
        "-threads",
        "2",
    ]);
    if transparent {
        // Direct2D uses premultiplied alpha. Preserve the layer for close-ups
        // without sampling or chroma-keying any part of the user's screen.
        command.args(["-c:v", "qtrle", "-pix_fmt", "argb"]);
    } else {
        command.args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "16",
            "-movflags",
            "+faststart",
        ]);
    }
    let mut child = command.arg(&path).stdin(Stdio::piped()).spawn().unwrap();
    let mut g = Guide {
        bar,
        transparent,
        night: layer(&mut scene, night()),
        caption: layer(&mut scene, caption(0)),
        cursor: layer(&mut scene, pointer()),
        scene,
        mouse: (794., 583.),
        pressed: false,
        started: 0,
        frames: 0,
        clock: Instant::now(),
        feed: child.stdin.take().unwrap(),
        cuts: Vec::new(),
    };
    demonstrate(&mut g);
    let data =
        serde_json::json!({"frames":g.frames,"size":[width,height],"fps":FPS,"chapters":g.cuts});
    println!("{data}");
    drop(g);
    assert!(child.wait().unwrap().success());
    fs::write(dir.join("guide.json"), data.to_string()).unwrap();
    unsafe { CoUninitialize() }
}
