//! UI language is independent of the input method and the user's data.
//! Translate identifiers as late as possible so a live language change also
//! refreshes views cached by individual modules.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};
pub(crate) mod apps;
mod desktop_menu;
mod interface;
mod media;
pub(crate) mod planner;
mod spaces;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Language {
    Russian,
    English,
    Chinese,
    #[default]
    #[serde(other)]
    System,
}
static LANGUAGE: AtomicU8 = AtomicU8::new(Language::Russian as u8);

impl Language {
    pub(crate) const ALL: [Self; 4] = [Self::System, Self::Russian, Self::English, Self::Chinese];
    pub(crate) fn tag(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Russian => "ru",
            Self::English => "en",
            Self::Chinese => "zh-CN",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::System => tr("Как в Windows"),
            Self::Russian => "Русский",
            Self::English => "English",
            Self::Chinese => "简体中文",
        }
    }
    fn for_langid(id: u16) -> Self {
        match id & 0x03ff {
            0x19 => Self::Russian,
            0x04 => Self::Chinese,
            _ => Self::English,
        }
    }
    pub(crate) fn system() -> Self {
        Self::for_langid(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() })
    }
    pub(crate) fn apply(self) {
        let locale = if self == Self::System {
            Self::system()
        } else {
            self
        };
        LANGUAGE.store(locale as u8, Ordering::Relaxed);
    }
}
pub(crate) fn preview_language() {
    match std::env::var("LUNOKRAY_PREVIEW_LANGUAGE").as_deref() {
        Ok("en") => Language::English,
        Ok("zh" | "zh-CN") => Language::Chinese,
        Ok("system") => Language::System,
        _ => Language::Russian,
    }
    .apply();
}
#[inline]
pub(crate) fn language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        n if n == Language::English as u8 => Language::English,
        n if n == Language::Chinese as u8 => Language::Chinese,
        _ => Language::Russian,
    }
}
#[inline]
pub(crate) fn pick<T>(ru: T, en: T, zh: T) -> T {
    match language() {
        Language::English => en,
        Language::Chinese => zh,
        _ => ru,
    }
}
fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    interface::lookup(s)
        .or_else(|| apps::lookup(s))
        .or_else(|| media::lookup(s))
        .or_else(|| planner::lookup(s))
        .or_else(|| spaces::lookup(s))
        .or_else(|| desktop_menu::lookup(s))
}
pub(crate) fn tr(s: &str) -> &str {
    let lang = language();
    if lang == Language::Russian
        || s.is_empty()
        || (s.is_ascii()
            && !matches!(
                s,
                "Glass" | "Bluetooth" | "Wi-Fi" | "Ethernet" | "Start" | "Windows" | "Desktop"
            ))
    {
        return s;
    }
    match (lang, lookup(s)) {
        (Language::English, Some((en, _))) => en,
        (Language::Chinese, Some((_, zh))) => zh,
        _ => s,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_variants_use_the_windows_display_language() {
        for id in [0x0419, 0x0819] {
            assert_eq!(Language::for_langid(id), Language::Russian)
        }
        for id in [0x0404, 0x0804, 0x0c04, 0x1004, 0x1404] {
            assert_eq!(Language::for_langid(id), Language::Chinese)
        }
        for id in [0x0409, 0x0809, 0x407, 0x0411, 0] {
            assert_eq!(Language::for_langid(id), Language::English)
        }
    }
    #[test]
    fn keeps_legacy_preferences_with_unknown_locale() {
        let c: crate::config::Config =
            serde_json::from_str(r#"{"Language":"future","Music":false}"#).unwrap();
        assert_eq!(c.language, Language::System);
        assert!(!c.music);
        for locale in Language::ALL {
            let s = serde_json::to_string(&locale).unwrap();
            assert_eq!(serde_json::from_str::<Language>(&s).unwrap(), locale);
        }
    }
}
