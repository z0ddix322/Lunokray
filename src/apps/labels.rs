//! Window captions for the thumbnail strip and the taskbar menu.
//! Format once per snapshot. Only the menu already names the application.
use std::collections::HashMap;

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
        || (!a.is_ascii()
            && a.chars()
                .flat_map(char::to_lowercase)
                .eq(b.chars().flat_map(char::to_lowercase)))
}

fn caption<'a>(app: &'a str, title: &'a str) -> &'a str {
    let title = title.trim();
    if title.is_empty() || same_name(title, app) {
        return app;
    }
    for separator in [" — ", " – ", " - ", " | ", " · "] {
        if let Some((name, suffix)) = title.rsplit_once(separator)
            && !name.trim().is_empty()
            && same_name(suffix.trim(), app)
        {
            return name.trim();
        }
    }
    title
}

pub(crate) fn window_labels<'a>(
    app: &'a str,
    titles: impl Iterator<Item = &'a str>,
    has_app_header: bool,
) -> Vec<String> {
    let app = app.trim();
    let labels: Vec<_> = titles.map(|title| caption(app, title)).collect();
    if let [title] = labels.as_slice() {
        let single = if has_app_header && same_name(title, app) {
            crate::i18n::tr("Переключиться на окно")
        } else if title.is_empty() {
            crate::i18n::tr("Окно")
        } else {
            *title
        };
        return vec![single.to_owned()];
    }
    let folded: Vec<_> = labels.iter().map(|s| s.to_lowercase()).collect();
    let mut count = HashMap::with_capacity(labels.len());
    for name in &folded {
        *count.entry(name).or_insert(0usize) += 1;
    }
    let app = app.to_lowercase();
    labels
        .into_iter()
        .enumerate()
        .map(|(i, label)| {
            if label.is_empty() || folded[i] == app {
                format!("{} {}", crate::i18n::tr("Окно"), i + 1)
            } else if count[&folded[i]] > 1 {
                format!("{} · {label}", i + 1)
            } else {
                label.to_owned()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_repeated_heading_is_replaced_by_a_verb() {
        for title in ["", "Фото", "ФОТО", "  Фото — Фото "] {
            assert_eq!(window_labels("Фото", [title].into_iter(), false), ["Фото"]);
            assert_eq!(
                window_labels("Фото", [title].into_iter(), true),
                ["Переключиться на окно"]
            );
        }
        assert_eq!(
            window_labels("Фото", ["Закат — ФОТО"].into_iter(), true),
            ["Закат"]
        );
        assert_eq!(caption("Фото", "Книга — Фотограф"), "Книга — Фотограф");
        assert_eq!(caption("Фото", "Книга — Фото · 2"), "Книга — Фото · 2");
    }
    #[test]
    fn repeated_program_titles_turn_into_distinguishable_window_titles() {
        let titles = [
            "Записки",
            "  записки ",
            "Проект — Записки",
            "Инструкция - Записки",
        ];
        for head in [true, false] {
            assert_eq!(
                window_labels("Записки", titles.into_iter(), head),
                ["Окно 1", "Окно 2", "Проект", "Инструкция"]
            );
        }
        let titled = ["Фото", "Закат — Фото", "Парк", "ЗАКАТ"];
        assert_eq!(
            window_labels("Фото", titled.into_iter(), false),
            ["Окно 1", "2 · Закат", "Парк", "4 · ЗАКАТ"]
        );
    }
}
