//! The preview and the live menu share this model. It carries no paths,
//! window handles or commands supplied by the caller.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sort {
    Name,
    Size,
    Kind,
    Modified,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Flyout {
    View,
    Sort,
    Create,
    Delete,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Fly(Flyout),
    Native,
    Refresh,
    Display,
    Personalize,
    Settings,
    Size(i32),
    Arrange,
    Snap,
    SortBy(Sort),
    Folder,
    Document,
    Cut,
    Copy,
    Rename,
    ConfirmDelete,
    Cancel,
    Open,
    OpenWith,
    Properties,
}
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Background {
    pub size: i32,
    pub arrange: bool,
    pub snap: bool,
    pub sort: Option<(Sort, bool)>,
}
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Selection {
    pub count: u32,
    pub cut: bool,
    pub copy: bool,
    pub rename: bool,
    pub delete: bool,
    pub folder: bool,
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Target {
    Background(Background),
    Selected(Selection),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub action: Action,
    pub label: &'static str,
    pub glyph: &'static str,
    pub shortcut: &'static str,
    pub line: bool,
    pub enabled: bool,
    pub checked: bool,
}
impl Row {
    fn new(action: Action, label: &'static str, glyph: &'static str) -> Self {
        Self {
            action,
            label,
            glyph,
            shortcut: "",
            line: false,
            enabled: true,
            checked: false,
        }
    }
    fn line(mut self) -> Self {
        self.line = true;
        self
    }
    fn key(mut self, s: &'static str) -> Self {
        self.shortcut = s;
        self
    }
    fn enable(mut self, v: bool) -> Self {
        self.enabled = v;
        self
    }
    fn check(mut self, v: bool) -> Self {
        self.checked = v;
        self
    }
}
impl Target {
    pub fn rows(self, sub: Option<Flyout>) -> Vec<Row> {
        use Action::*;
        let r = Row::new;
        let native = r(Native, "Меню Windows", "\u{e712}")
            .line()
            .key("Shift+F10");
        match (self, sub) {
            (Self::Background(_), None) => vec![
                // The taskbar uses "Вид" for Look; Explorer calls this menu View.
                r(
                    Fly(Flyout::View),
                    crate::i18n::pick("Вид", "View", "查看"),
                    "\u{e8a9}",
                ),
                r(Fly(Flyout::Sort), "Сортировка", "\u{e8cb}"),
                r(Refresh, "Обновить", "\u{e72c}").key("F5"),
                r(Fly(Flyout::Create), "Создать", "\u{e710}").line(),
                r(Display, "Параметры экрана", "\u{e7f4}").line(),
                r(Personalize, "Персонализация", "\u{e790}"),
                r(Settings, "Настроить Лунокрай", "\u{e713}"),
                native,
            ],
            (Self::Background(b), Some(Flyout::View)) => vec![
                r(Size(96), "Крупные значки", "\u{eca5}").check(b.size >= 72),
                r(Size(48), "Обычные значки", "\u{e8a9}").check((40..72).contains(&b.size)),
                r(Size(32), "Мелкие значки", "\u{f0e2}").check((1..40).contains(&b.size)),
                r(Arrange, "Автоматически", "\u{e8fd}")
                    .line()
                    .check(b.arrange),
                r(Snap, "Выровнять по сетке", "\u{f0e2}").check(b.snap),
            ],
            (Self::Background(b), Some(Flyout::Sort)) => [
                (Sort::Name, "Имя", "\u{e8d2}"),
                (Sort::Size, "Размер", "\u{e740}"),
                (Sort::Kind, "Тип элемента", "\u{e8a5}"),
                (Sort::Modified, "Дата изменения", "\u{e787}"),
            ]
            .map(|(by, label, glyph)| {
                let key = match b.sort {
                    Some((current, asc)) if current == by => {
                        if asc {
                            "↑"
                        } else {
                            "↓"
                        }
                    }
                    _ => "",
                };
                r(SortBy(by), label, glyph).key(key).check(!key.is_empty())
            })
            .into(),
            (Self::Background(_), Some(Flyout::Create)) => vec![
                r(Folder, "Папку", "\u{e8b7}"),
                r(Document, "Текстовый документ", "\u{e8a5}"),
                r(Native, "Другие типы файлов", "\u{e712}").line(),
            ],
            (Self::Selected(s), None) => {
                let mut v = vec![
                    r(Cut, "Вырезать", "\u{e8c6}").enable(s.cut),
                    r(Copy, "Копировать", "\u{e8c8}").enable(s.copy),
                    r(Rename, "Переименовать", "\u{e8ac}").enable(s.count == 1 && s.rename),
                    r(Fly(Flyout::Delete), "Удалить", "\u{e74d}").enable(s.delete),
                    r(Open, "Открыть", "\u{e8a7}").key("Enter").line(),
                ];
                if s.count == 1 && !s.folder {
                    v.push(r(OpenWith, "Открыть с помощью", "\u{e8a5}"));
                }
                v.push(r(Properties, "Свойства", "\u{e946}").key("Alt+Enter"));
                v.push(native);
                v
            }
            (Self::Selected(s), Some(Flyout::Delete)) if s.delete && s.count > 0 => vec![
                r(Cancel, "Отмена", "\u{e711}"),
                r(ConfirmDelete, "Удалить", "\u{e74d}"),
            ],
            _ => Vec::new(),
        }
    }
    // A row ID from a hidden menu, a disabled operation or a different
    // target must never turn into a Shell action.
    pub fn allows(self, sub: Option<Flyout>, action: Action) -> bool {
        self.rows(sub)
            .iter()
            .any(|r| r.enabled && r.action == action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_and_file_operations_cannot_cross() {
        let bg = Target::Background(Background::default());
        let files = Target::Selected(Selection {
            count: 2,
            rename: true,
            delete: true,
            ..Selection::default()
        });
        assert!(!files.allows(None, Action::Rename));
        assert!(!files.allows(None, Action::OpenWith));
        assert!(!files.allows(Some(Flyout::Create), Action::Folder));
        assert!(!bg.allows(Some(Flyout::Delete), Action::ConfirmDelete));
        assert!(!bg.allows(None, Action::Cut));
        assert!(bg.allows(Some(Flyout::Create), Action::Document));
    }
    #[test]
    fn delete_requires_capability_and_separate_confirmation() {
        let first = Target::Selected(Selection {
            count: 1,
            delete: true,
            ..Selection::default()
        });
        assert!(!first.allows(None, Action::ConfirmDelete));
        assert_eq!(first.rows(Some(Flyout::Delete))[0].action, Action::Cancel);
        assert!(first.allows(Some(Flyout::Delete), Action::ConfirmDelete));
        let blocked = Target::Selected(Selection {
            count: 1,
            ..Selection::default()
        });
        assert!(!blocked.allows(None, Action::Fly(Flyout::Delete)));
        assert!(!blocked.allows(Some(Flyout::Delete), Action::ConfirmDelete));
    }
}
