use crate::layout::{FAMILIES, IDS, N, default_order};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
pub const COLORS: [u32; 8] = [
    0xffb397f9, 0xff77c8ff, 0xff7cdbc8, 0xff9de299, 0xffffd184, 0xffff996e, 0xffff99bf, 0xffdee5fa,
];
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Config {
    pub language: crate::i18n::Language,
    pub islands: bool,
    pub desktop_menu: bool,
    pub custom_pointers: bool,
    pub system_pointers: bool,
    pub pointer_style: crate::pointers::Design,
    pub overlay_windows: bool,
    pub taskbar: crate::taskbar::Options,
    #[serde(alias = "Crown")]
    pub dock: crate::dock::Options,
    #[serde(deserialize_with = "crate::clusters::read_order")]
    pub order: [String; N],
    pub accent: usize,
    pub motion: bool,
    pub calm: bool,
    pub spring: bool,
    pub themes: crate::themes::Selection,
    pub windows_notices: bool,
    pub notice_banners: bool,
    pub banners: crate::banner::Options,
    pub arrangement: crate::arrangement::Options,
    pub clip_history: bool,
    pub exclusive_banners: bool,
    pub music: bool,
    pub start_key: bool,
    pub seconds: bool,
    pub hide_in_games: bool,
    pub glass: bool,
    pub glass_level: u8,
    pub live_desktop: bool,
    pub wallpaper_palette: u8,
    pub wallpaper_speed: u8,
    pub wallpaper_snow: bool,
    pub winter_snow: bool,
    pub wallpaper_paused: bool,
    pub wallpaper_files: Vec<PathBuf>,
    pub wallpaper_choice: Option<usize>,
    pub auto_hide: bool,
    pub sizes: crate::sizing::Sizes,
    pub panel_colors: crate::panel_color::Palette,
    #[serde(skip_serializing)]
    pub compact: bool,
    pub flat: bool,
    pub bottom: f32,
    #[serde(flatten)]
    other: serde_json::Map<String, serde_json::Value>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            language: Default::default(),
            islands: true,
            desktop_menu: false,
            custom_pointers: true,
            system_pointers: false,
            pointer_style: Default::default(),
            overlay_windows: false,
            taskbar: Default::default(),
            dock: Default::default(),
            order: default_order(),
            accent: 0,
            motion: true,
            calm: false,
            spring: false,
            themes: Default::default(),
            windows_notices: false,
            notice_banners: true,
            banners: Default::default(),
            arrangement: Default::default(),
            clip_history: true,
            exclusive_banners: false,
            music: true,
            start_key: true,
            seconds: false,
            hide_in_games: true,
            glass: true,
            glass_level: 2,
            live_desktop: false,
            wallpaper_palette: 0,
            wallpaper_speed: 1,
            wallpaper_snow: false,
            winter_snow: true,
            wallpaper_paused: false,
            wallpaper_files: vec![],
            wallpaper_choice: None,
            auto_hide: false,
            sizes: Default::default(),
            panel_colors: Default::default(),
            compact: false,
            flat: false,
            bottom: 4.,
            other: Default::default(),
        }
    }
}
impl Config {
    pub fn path() -> PathBuf {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Lunokray")
    }
    pub fn load(dir: &Path) -> Self {
        let mut cfg: Self = fs::read_to_string(dir.join("preferences.json"))
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        if !IDS.iter().all(|key| cfg.order.iter().any(|id| id == key)) {
            cfg.order = default_order();
        }
        // Keep a four-item Order on disk so a rollback to 2.11 cannot
        // discard the whole profile. Honour edits made by an older build.
        if let Some(value) = cfg.other.remove("ButtonOrder")
            && let Ok(order) = serde_json::from_value::<[String; N]>(value)
            && IDS.iter().all(|id| order.iter().any(|key| key == id))
            && Self::base_order(&order) == Self::base_order(&cfg.order)
        {
            cfg.order = order;
        }
        if cfg.accent >= COLORS.len() {
            cfg.accent = 0;
        }
        if cfg.calm {
            cfg.spring = false;
        }
        cfg.themes.validate();
        cfg.bottom = cfg.bottom.clamp(0., crate::sizing::MAX_BOTTOM as f32);
        cfg.sizes.validate();
        cfg.pointer_style.validate();
        cfg.panel_colors.validate();
        cfg.dock.strength = cfg.dock.strength.clamp(1, 100);
        cfg.dock.colors.validate();
        if cfg.compact {
            // Migrate the pre-2.9 density switch once, without scaling twice.
            if cfg.sizes == crate::sizing::Sizes::default() {
                cfg.sizes.panel = if cfg.islands { 90 } else { 87 };
                cfg.sizes.gap = 5;
            }
            cfg.compact = false;
        }
        cfg.glass_level = cfg.glass_level.clamp(1, 3);
        cfg.wallpaper_palette = cfg.wallpaper_palette.min(3);
        cfg.wallpaper_speed = cfg.wallpaper_speed.min(2);
        cfg.wallpaper_choice = cfg
            .wallpaper_choice
            .filter(|&i| i < cfg.wallpaper_files.len());
        cfg
    }
    fn base_order(order: &[String; N]) -> Vec<&str> {
        order
            .iter()
            .map(String::as_str)
            .filter(|id| IDS[..FAMILIES].contains(id))
            .collect()
    }
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("preferences.new");
        let mut doc = serde_json::to_value(self)?;
        doc["Order"] = serde_json::to_value(Self::base_order(&self.order))?;
        doc["ButtonOrder"] = serde_json::to_value(&self.order)?;
        fs::write(&tmp, serde_json::to_vec_pretty(&doc)?)?;
        fs::rename(tmp, dir.join("preferences.json"))
    }
    pub fn sequence(&self) -> [usize; N] {
        std::array::from_fn(|i| IDS.iter().position(|s| *s == self.order[i]).unwrap_or(i))
    }
    pub(crate) fn spring_enabled(&self) -> bool {
        self.motion && self.spring && !self.calm
    }
    pub fn material(&self) -> u8 {
        if self.glass {
            self.glass_level.clamp(1, 3)
        } else {
            0
        }
    }
    /// Keep the optional overlay independent of the winter scene. Visiting
    /// the snowy mountains must not change the other wallpapers.
    pub fn snowfall(&self) -> bool {
        if self.wallpaper_file().is_none() && self.wallpaper_palette == 3 {
            self.winter_snow
        } else {
            self.wallpaper_snow
        }
    }
    pub fn toggle_snowfall(&mut self) {
        let on = !self.live_desktop || !self.snowfall();
        if self.wallpaper_file().is_none() && self.wallpaper_palette == 3 {
            self.winter_snow = on;
        } else {
            self.wallpaper_snow = on;
        }
        // Changing an effect must not resume a manually paused clip.
        if !self.live_desktop
            || (!on
                && self
                    .wallpaper_file()
                    .is_some_and(|p| !crate::system::is_video(p)))
        {
            self.wallpaper_paused = false;
        }
        self.live_desktop = true;
    }
    pub fn wallpaper_file(&self) -> Option<&Path> {
        self.wallpaper_choice
            .and_then(|i| self.wallpaper_files.get(i))
            .map(PathBuf::as_path)
    }
    pub fn color(&self) -> u32 {
        COLORS[self.accent.min(7)]
    }
}
fn programs() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("Microsoft/Windows/Start Menu/Programs")
}
fn startup() -> PathBuf {
    let dir = programs().join("Startup");
    let previous = dir.join("Лунокрай.lnk");
    if previous.is_file() {
        previous
    } else {
        dir.join("Lunokray.lnk")
    }
}
pub fn auto() -> bool {
    startup().is_file()
}
pub fn toggle_auto(dir: &Path) -> std::io::Result<()> {
    use windows::Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile},
        UI::Shell::{IShellLinkW, ShellLink},
    };
    use windows::core::{HSTRING, Interface};
    if auto() {
        return fs::rename(startup(), dir.join("Startup.lnk"));
    }
    // Portable builds have no installer or Start Menu shortcut. Always point
    // to the current binary, including after a user moves or upgrades it.
    let path = std::env::current_exe()?;
    let dst = startup();
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let result = || -> windows::core::Result<()> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(path.as_os_str()))?;
            if let Some(parent) = path.parent() {
                link.SetWorkingDirectory(&HSTRING::from(parent.as_os_str()))?;
            }
            let persist: IPersistFile = link.cast()?;
            persist.Save(&HSTRING::from(dst.as_os_str()), true)
        }
    };
    result().map_err(|e| std::io::Error::other(e.to_string()))
}

#[test]
fn legacy_reader_and_independent_slots_roundtrip_the_same_profile() {
    use crate::layout::{APPS, DATE, LANG, SOUND};
    let path = std::env::temp_dir().join(format!(
        "Lunokray-order-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&path).unwrap();
    let mut cfg = Config::default();
    cfg.arrangement.top[DATE] = true;
    cfg.join_by(LANG, DATE, false);
    cfg.position_by(SOUND, APPS, false);
    cfg.accent = 6;
    cfg.save(&path).unwrap();
    let file = path.join("preferences.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        doc["Order"],
        serde_json::json!(["apps", "music", "controls", "date"])
    );
    let current = Config::load(&path);
    assert_eq!(cfg.order, current.order);
    assert_eq!(cfg.arrangement, current.arrangement);
    doc["Order"] = serde_json::json!(["date", "apps", "controls", "music"]);
    fs::write(&file, serde_json::to_vec(&doc).unwrap()).unwrap();
    let legacy = Config::load(&path);
    assert_eq!(legacy.sequence()[0], DATE);
    assert_eq!(legacy.accent, 6);
    fs::remove_file(file).unwrap();
    fs::remove_dir(path).unwrap();
}
