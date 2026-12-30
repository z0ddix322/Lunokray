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
    Paste,
    Folder,
    Document,
    Cut,
    Copy,
    Rename,
    ConfirmDelete,
    Cancel,
    Open,
    OpenWith,
    AddToShelf,
    Properties,
    FolderProperties,
}
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Background {
    pub explorer: bool,
    pub can_create: bool,
    pub can_paste: bool,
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
            (Self::Background(b), None) => {
                let mut rows = vec![
                    // The taskbar uses "Вид" for Look; Explorer calls this menu View.
                    r(
                        Fly(Flyout::View),
                        crate::i18n::pick("Вид", "View", "查看"),
                        "\u{e8a9}",
                    ),
                    r(Fly(Flyout::Sort), "Сортировка", "\u{e8cb}"),
                    r(Refresh, "Обновить", "\u{e72c}").key("F5"),
                ];
                let create = r(Fly(Flyout::Create), "Создать", "\u{e710}").enable(b.can_create);
                if b.explorer || b.can_paste {
                    rows.push(
                        r(Paste, "Вставить", "\u{e77f}")
                            .key("Ctrl+V")
                            .line()
                            .enable(b.can_paste),
                    );
                    rows.push(create);
                } else {
                    rows.push(create.line());
                }
                if b.explorer {
                    rows.push(
                        r(FolderProperties, "Свойства папки", "\u{e946}")
                            .key("Alt+Enter")
                            .line(),
                    );
                } else {
                    rows.extend([
                        r(Display, "Параметры экрана", "\u{e7f4}").line(),
                        r(Personalize, "Персонализация", "\u{e790}"),
                        r(Settings, "Настроить Лунокрай", "\u{e713}"),
                    ]);
                }
                rows.push(native);
                rows
            }
            (Self::Background(b), Some(Flyout::View)) => {
                let mut rows = vec![
                    r(Size(96), "Крупные значки", "\u{eca5}").check(b.size >= 72),
                    r(Size(48), "Обычные значки", "\u{e8a9}").check((40..72).contains(&b.size)),
                    r(Size(32), "Мелкие значки", "\u{f0e2}").check((1..40).contains(&b.size)),
                ];
                if !b.explorer {
                    rows.extend([
                        r(Arrange, "Автоматически", "\u{e8fd}")
                            .line()
                            .check(b.arrange),
                        r(Snap, "Выровнять по сетке", "\u{f0e2}").check(b.snap),
                    ]);
                }
                rows
            }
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
            (Self::Background(b), Some(Flyout::Create)) if b.can_create => vec![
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
                    r(Open, "Открыть", "\u{e8a7}")
                        .key("Enter")
                        .line()
                        .enable(s.count <= 15),
                ];
                if s.count == 1 && !s.folder {
                    v.push(r(OpenWith, "Открыть с помощью", "\u{e8a5}"));
                }
                if s.count > 0 {
                    v.push(r(AddToShelf, "На полку", "\u{e8b7}"));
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
    fn large_groups_keep_clipboard_and_properties_without_bulk_launch() {
        let group = Target::Selected(Selection {
            count: 653,
            folder: true,
            rename: true,
            cut: true,
            copy: true,
            delete: true,
        });
        for action in [
            Action::Cut,
            Action::Copy,
            Action::AddToShelf,
            Action::Properties,
            Action::Native,
        ] {
            assert!(group.allows(None, action));
        }
        for action in [
            Action::Rename,
            Action::OpenWith,
            Action::Open,
            Action::ConfirmDelete,
        ] {
            assert!(!group.allows(None, action));
        }
        assert!(group.allows(Some(Flyout::Delete), Action::ConfirmDelete));
    }

    #[test]
    fn shelf_is_a_selection_command_only() {
        for folder in [true, false] {
            for count in [0, 1, 2, 653] {
                let selected = Target::Selected(Selection {
                    folder,
                    count,
                    delete: true,
                    ..Default::default()
                });
                assert_eq!(selected.allows(None, Action::AddToShelf), count > 0);
                assert!(!selected.allows(Some(Flyout::Delete), Action::AddToShelf));
            }
        }
        for explorer in [true, false] {
            let background = Target::Background(Background {
                explorer,
                ..Default::default()
            });
            assert!(!background.allows(None, Action::AddToShelf));
        }
    }

    #[test]
    fn background_and_file_operations_cannot_cross() {
        let bg = Target::Background(Background {
            can_create: true,
            ..Background::default()
        });
        let files = Target::Selected(Selection {
            count: 2,
            rename: true,
            delete: true,
            ..Selection::default()
        });
        assert!(!files.allows(None, Action::Rename));
        assert!(!files.allows(None, Action::OpenWith));
        assert!(!files.allows(None, Action::Paste));
        assert!(!files.allows(None, Action::FolderProperties));
        assert!(!files.allows(Some(Flyout::Create), Action::Folder));
        assert!(!bg.allows(Some(Flyout::Delete), Action::ConfirmDelete));
        assert!(!bg.allows(None, Action::Cut));
        assert!(bg.allows(Some(Flyout::Create), Action::Document));
    }
    #[test]
    fn explorer_background_uses_folder_actions_and_icon_sizes_only() {
        use Action::*;
        let target = Target::Background(Background {
            explorer: true,
            size: 48,
            ..Background::default()
        });
        let actions = |sub| {
            target
                .rows(sub)
                .into_iter()
                .map(|r| r.action)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            actions(None),
            [
                Fly(Flyout::View),
                Fly(Flyout::Sort),
                Refresh,
                Paste,
                Fly(Flyout::Create),
                FolderProperties,
                Native,
            ]
        );
        assert_eq!(actions(Some(Flyout::View)), [Size(96), Size(48), Size(32)]);
        assert!(!target.allows(None, Properties));
        assert!(target.allows(None, FolderProperties));
        assert!(target.allows(Some(Flyout::Sort), SortBy(Sort::Name)));
        let desktop = Target::Background(Background {
            can_create: true,
            ..Background::default()
        });
        assert!(!desktop.allows(None, FolderProperties));
        assert!(desktop.allows(Some(Flyout::View), Arrange));
        assert!(desktop.allows(Some(Flyout::View), Snap));
        assert!(desktop.allows(None, Settings));
    }
    #[test]
    fn create_and_paste_permissions_are_independent_even_with_a_stale_flyout() {
        let sub = Some(Flyout::Create);
        for explorer in [false, true] {
            for can_create in [false, true] {
                for can_paste in [false, true] {
                    let target = Target::Background(Background {
                        explorer,
                        can_create,
                        can_paste,
                        ..Background::default()
                    });
                    assert_eq!(
                        target.rows(None).iter().any(|r| r.action == Action::Paste),
                        explorer || can_paste
                    );
                    assert_eq!(target.allows(None, Action::Paste), can_paste);
                    assert_eq!(target.allows(None, Action::Fly(Flyout::Create)), can_create);
                    assert_eq!(target.rows(sub).is_empty(), !can_create);
                    for action in [Action::Folder, Action::Document] {
                        assert!(!target.allows(None, action));
                        assert_eq!(target.allows(sub, action), can_create);
                    }
                    assert!(!target.allows(sub, Action::Paste));
                }
            }
        }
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
