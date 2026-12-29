pub(super) fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    Some(match s {
        "Работа" => ("Work", "工作"),
        "Игры" => ("Gaming", "游戏"),
        "Учёба" => ("Study", "学习"),
        "Вечер" => ("Evening", "晚间"),
        "Набор" => ("Workspace", "工作区"),
        "В наборе может быть до 48 приложений" => (
            "Choose up to 48 apps per workspace",
            "每个工作区最多可添加 48 个应用",
        ),
        "Проверьте состав и расположение окон" => (
            "Check the apps and window positions",
            "请检查应用和窗口位置",
        ),
        "Не удалось сохранить наборы" => {
            ("Couldn’t save workspaces", "无法保存工作区")
        }
        "Откройте обычные окна приложений для снимка" => (
            "Open standard app windows to save a layout",
            "请先打开普通应用窗口再保存布局",
        ),
        "Для снимка выберите до 48 приложений и 128 окон" => (
            "Select up to 48 apps and 128 windows",
            "最多可选 48 个应用和 128 个窗口",
        ),
        "Набор отключён. Окна остались открыты." => (
            "Workspace off. Your windows are still open.",
            "已停用工作区，窗口仍保持打开。",
        ),
        "Снимок недоступен в режиме проверки" => (
            "Layout capture is unavailable in preview mode",
            "预览模式下无法保存布局",
        ),
        "Состав и позиции окон сохранены" => {
            ("Apps and window layout saved", "已保存应用和窗口布局")
        }
        "Позиции открытых окон сохранены" => {
            ("Open window positions saved", "已保存当前窗口位置")
        }
        "Рабочие пространства" => ("Workspaces", "工作区"),
        "Запускать настроенные наборы по Win + Alt + 1–9" => (
            "Run configured workspaces with Win + Alt + 1–9",
            "按 Win + Alt + 1–9 启动已配置的工作区",
        ),
        "Ошибка чтения наборов" => {
            ("Couldn’t read workspaces", "无法读取工作区")
        }
        "Не удалось прочитать наборы. Сохранение отключено." => {
            (
                "Couldn’t read workspaces. Saving is disabled.",
                "无法读取工作区，已停用保存功能。",
            )
        }
        "Предыдущая страница" => ("Previous page", "上一页"),
        "Следующая страница" => ("Next page", "下一页"),
        "Выбор приложений" => ("Choose apps", "选择应用"),
        "Отмена" => ("Cancel", "取消"),
        "Готово" => ("Done", "完成"),
        "Поиск среди закреплённых и открытых" => {
            ("Search pinned and open apps", "搜索已固定和已打开的应用")
        }
        "Приложения не найдены" => ("No apps found", "未找到应用"),
        "Откройте приложение или измените поиск" => (
            "Open an app or change your search",
            "请打开应用或更改搜索条件",
        ),
        "Закреплено · Открыто" => ("Pinned · Open", "已固定 · 已打开"),
        "Закреплено" => ("Pinned", "已固定"),
        "Открыто" => ("Open", "已打开"),
        "Выбрано" => ("Selected", "已选择"),
        "Сохранить текущие окна?" => {
            ("Save the current layout?", "保存当前布局？")
        }
        "Очистить набор?" => ("Clear this workspace?", "清空此工作区？"),
        "Снимок заменит приложения и позиции в этом наборе." => {
            (
                "This replaces the apps and window positions in this workspace.",
                "当前布局将替换此工作区的应用和窗口位置。",
            )
        }
        "Название, приложения и позиции будут удалены." => (
            "The name, app list and window positions will be removed.",
            "将移除名称、应用列表和窗口位置。",
        ),
        "Документы, вкладки и заголовки окон не сохраняются." => {
            (
                "Documents, tabs and window titles won’t be saved.",
                "不会保存文档、标签页和窗口标题。",
            )
        }
        "Открытые окна останутся на месте." => (
            "Your open windows will stay where they are.",
            "当前打开的窗口将保持不变。",
        ),
        "Сохранить снимок" => ("Save layout", "保存布局"),
        "Очистить набор" => ("Clear workspace", "清空工作区"),
        "Название набора" => ("Workspace name", "工作区名称"),
        "Сохранить название" => ("Save name", "保存名称"),
        "Пустое поле вернёт исходное название" => (
            "Leave blank to restore the default name",
            "留空即可恢复默认名称",
        ),
        "Введите название и нажмите Enter" => {
            ("Enter a name and press Enter", "输入名称后按 Enter")
        }
        "Переименовать набор" => ("Rename workspace", "重命名工作区"),
        "Запустить" => ("Launch", "启动"),
        "Настроить" => ("Set up", "设置"),
        "Отключить набор, не закрывая окна" => (
            "Turn off this workspace and keep windows open",
            "停用此工作区并保留已打开的窗口",
        ),
        "Отключить набор" => ("Turn off workspace", "停用工作区"),
        "Приложения" => ("Apps", "应用"),
        "Снимок всех окон" => ("Capture all windows", "保存全部窗口"),
        "Запомнить позиции" => ("Save positions", "记住窗口位置"),
        "Выберите приложения для набора" => {
            ("Choose apps for this workspace", "为此工作区选择应用")
        }
        "Можно сохранить и текущую раскладку окон." => (
            "You can also save your current window layout.",
            "也可以保存当前窗口布局。",
        ),
        "При запуске открытые приложения используются повторно." => {
            (
                "Apps that are already open will be reused.",
                "启动时会重复使用已打开的应用。",
            )
        }
        "Без позиции" => ("No layout", "未保存位置"),
        "Забыть позиции этого приложения" => (
            "Forget window positions for this app",
            "清除此应用的窗口位置",
        ),
        "Окна" => ("Windows", "窗口"),
        "Убрать из набора" => ("Remove from workspace", "从工作区移除"),
        "Запускаем приложения…" => ("Launching apps…", "正在启动应用…"),
        "Позиции сохраняются только для выбранных окон" => {
            (
                "Positions are saved only for selected apps",
                "仅保存所选应用的窗口位置",
            )
        }
        "Не показывать баннеры и не проигрывать звук в этом наборе" => {
            (
                "Mute Lunokray banners and sounds in this workspace",
                "在此工作区关闭 Lunokray 横幅和提示音",
            )
        }
        "Заглушить уведомления Лунокрая" => {
            ("Mute Lunokray notifications", "将 Lunokray 通知设为静音")
        }
        "История сохранится. Настройки Windows не изменятся." => {
            (
                "History is kept. Windows settings stay unchanged.",
                "保留通知记录，不更改 Windows 设置。",
            )
        }
        "Запуск недоступен в режиме проверки" => (
            "Launching is unavailable in preview mode",
            "预览模式下无法启动工作区",
        ),
        "Сначала выберите приложения" => {
            ("Choose apps first", "请先选择应用")
        }
        "Набор уже запускается" => {
            ("Workspace is already starting", "工作区正在启动")
        }
        "Уведомления Лунокрая выключены" => {
            ("Lunokray notifications muted", "已将 Lunokray 通知设为静音")
        }
        "Набор активирован" => ("Workspace active", "工作区已启用"),
        "Пропущено окон или приложений" => {
            ("Skipped windows or apps", "已跳过的窗口或应用")
        }
        _ => return None,
    })
}
