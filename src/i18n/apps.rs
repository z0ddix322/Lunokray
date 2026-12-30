//! Launcher, window previews, notification area and taskbar menus.
//! Keep dynamic window captions, filenames and app names out of this table.
pub(crate) fn search_names(s: &str) -> Option<(&'static str, &'static str)> {
    lookup(s)
}

pub(super) fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    Some(match s {
        "↑  ↓   Выбор      Enter   Открыть" => (
            "↑  ↓   Select      Enter   Open",
            "↑  ↓   选择      Enter   打开",
        ),
        "Архив" => ("Archive", "归档"),
        "Блокнот" => ("Notepad", "记事本"),
        "Быстрые настройки" => ("Quick settings", "快速设置"),
        "Быстрый доступ" => ("Quick access", "快速访问"),
        "Вверх" => ("Up", "向上"),
        "Вид панели" => ("Taskbar appearance", "任务栏外观"),
        "Видео" => ("Videos", "视频"),
        "Видео · Лунокрай" => ("Video · Lunokray", "视频 · Lunokray"),
        "Вниз" => ("Down", "向下"),
        "Восстановить" => ("Restore", "还原"),
        "Восстановить все окна" => ("Restore all windows", "还原所有窗口"),
        "Все окна" => ("All windows", "所有窗口"),
        "Выбор устройства звука" => ("Choose an audio device", "选择音频设备"),
        "Выбрано другое окно" => {
            ("A different window is selected", "已选择其他窗口")
        }
        "Выполнить…" => ("Run…", "运行…"),
        "Вычисление" => ("Calculation", "计算"),
        "Галерея" => ("Gallery", "图库"),
        "Графика" => ("Graphics", "图形"),
        "Группа окон изменилась" => {
            ("The window group has changed", "窗口组已更改")
        }
        "Дальше" => ("Next", "下一页"),
        "Дата и время" => ("Date and time", "日期和时间"),
        "Действие недоступно для этого окна" => (
            "This action is unavailable for this window",
            "此窗口不支持该操作",
        ),
        "Диспетчер задач" => ("Task Manager", "任务管理器"),
        "Диспетчер устройств" => ("Device Manager", "设备管理器"),
        "Дисплей" => ("Display", "显示器"),
        "Документы" => ("Documents", "文档"),
        "Доп. параметры дисплея" => {
            ("Advanced display settings", "高级显示设置")
        }
        "Дополнительные параметры сети" => {
            ("Advanced network settings", "高级网络设置")
        }
        "Достигнут предел закреплённых приложений" => (
            "You’ve reached the limit for pinned apps",
            "已达到固定应用的数量上限",
        ),
        "Ещё приложения" => ("More apps", "更多应用"),
        "За пределами сетки перенос отменится" => {
            ("Drop outside the grid to cancel", "拖出网格后松开可取消")
        }
        "Завершение работы или выход…" => {
            ("Shut down or sign out…", "关机或注销…")
        }
        "Загружаем приложения…" => ("Loading apps…", "正在加载应用…"),
        "Загрузка…" => ("Loading…", "正在加载…"),
        "Загрузки" => ("Downloads", "下载"),
        "Закрепить на панели" => ("Pin to taskbar", "固定到任务栏"),
        "Закрепить на панели задач" => ("Pin to taskbar", "固定到任务栏"),
        "Закреплено на панели" => ("Pinned to taskbar", "已固定到任务栏"),
        "Закреплено, но позицию сохранить не удалось" => (
            "Pinned, but the position couldn’t be saved",
            "已固定，但无法保存位置",
        ),
        "Закрыть" => ("Close", "关闭"),
        "Закрыть все окна" => ("Close all windows", "关闭所有窗口"),
        "Закрыть окно" => ("Close window", "关闭窗口"),
        "Заметки" => ("Notes", "便笺"),
        "Запуск от администратора недоступен" => (
            "Can’t run this app as administrator",
            "无法以管理员身份运行此应用",
        ),
        "Запуск от имени администратора" => {
            ("Run as administrator", "以管理员身份运行")
        }
        "Запуск от имени администратора отменён или недоступен" => {
            (
                "Administrative launch canceled or unavailable",
                "已取消或无法以管理员身份运行",
            )
        }
        "Запустить ещё раз" => ("Open another instance", "再启动一个实例"),
        "Запущено" => ("Running", "正在运行"),
        "Звонки" => ("Calls", "通话"),
        "Звук" => ("Sound", "声音"),
        "Значки в трее" => ("System tray icons", "系统托盘图标"),
        "Значок добавлен, но позицию сохранить не удалось" => {
            (
                "Icon added, but its position couldn’t be saved",
                "已添加图标，但无法保存位置",
            )
        }
        "Значок изменился. Обновите список." => (
            "The icon changed. Refresh the list.",
            "图标已更改。请刷新列表。",
        ),
        "Значок перемещён" => ("Icon moved", "已移动图标"),
        "Избранное" => ("Favorites", "收藏夹"),
        "Изменить размер" => ("Size", "调整大小"),
        "Изображения" => ("Pictures", "图片"),
        "Источники «Лунокрая»" => {
            ("Lunokray notification sources", "Lunokray 通知来源")
        }
        "Источники ODBC (x64)" => ("ODBC Data Sources (x64)", "ODBC 数据源 (x64)"),
        "Источники ODBC (x86)" => ("ODBC Data Sources (x86)", "ODBC 数据源 (x86)"),
        "Календарь" => ("Calendar", "日历"),
        "Калькулятор" => ("Calculator", "计算器"),
        "Камера" => ("Camera", "相机"),
        "Картинка в картинке" => ("Picture in Picture", "画中画"),
        "Карты" => ("Maps", "地图"),
        "Книги" => ("Books", "图书"),
        "Кнопки и поведение панели" => {
            ("Taskbar buttons and behaviors", "任务栏按钮和行为")
        }
        "Командная строка" => ("Command Prompt", "命令提示符"),
        "Контакты" => ("Contacts", "联系人"),
        "Лунокрай" => ("Lunokray", "Lunokray"),
        "Магазин" => ("Store", "商店"),
        "Многозадачность" => ("Multitasking", "多任务处理"),
        "Музыка" => ("Music", "音乐"),
        "Музыка и видео" => ("Music and video", "音乐和视频"),
        "Мышь" => ("Mouse", "鼠标"),
        "На панели" => ("Pinned", "已固定"),
        "Назад" => ("Back", "返回"),
        "Найдено" => ("Results", "搜索结果"),
        "Поиск приложений, файлов, папок и окон" => (
            "Search apps, files, folders and windows",
            "搜索应用、文件、文件夹和窗口",
        ),
        "Поиск файлов на дисках…" => {
            ("Searching local drives…", "正在搜索本地磁盘…")
        }
        "Не удалось открыть выбранный файл" => {
            ("Could not open this file", "无法打开此文件")
        }
        "Найдите приложение, окно или введите выражение" => {
            (
                "Search for an app or window, or enter a calculation",
                "查找应用或窗口，或输入算式",
            )
        }
        "Напоминания" => ("Reminders", "提醒"),
        "Настроить дату и время" => ("Adjust date and time", "调整日期和时间"),
        "Настройки" => ("Settings", "设置"),
        "Настройки «Лунокрая»" => ("Lunokray settings", "Lunokray 设置"),
        "Наушники" => ("Headphones", "耳机"),
        "Не все окна приняли команду" => {
            ("Some windows didn’t respond", "部分窗口未响应")
        }
        "Не удалось восстановить окно" => {
            ("Couldn’t restore the window", "无法还原窗口")
        }
        "Не удалось запустить команду" => {
            ("Couldn’t run the command", "无法运行命令")
        }
        "Не удалось обновить список закреплений" => {
            ("Couldn’t update pinned apps", "无法更新已固定的应用")
        }
        "Не удалось открыть выбранное средство Windows" => (
            "Couldn’t open the selected Windows tool",
            "无法打开所选的 Windows 工具",
        ),
        "Не удалось открыть команду приложения" => {
            ("Couldn’t run the app command", "无法执行应用命令")
        }
        "Не удалось открыть свойства файла" => {
            ("Couldn’t open file properties", "无法打开文件属性")
        }
        "Не удалось показать файл в Проводнике" => (
            "Couldn’t show the file in File Explorer",
            "无法在文件资源管理器中显示该文件",
        ),
        "Не удалось развернуть окно" => {
            ("Couldn’t maximize the window", "无法最大化窗口")
        }
        "Не удалось свернуть окно" => {
            ("Couldn’t minimize the window", "无法最小化窗口")
        }
        "Не удалось сохранить закрепление" => {
            ("Couldn’t save the pin", "无法保存固定项")
        }
        "Не удалось сохранить порядок значков трея" => {
            ("Couldn’t save the tray icon order", "无法保存托盘图标顺序")
        }
        "Недавние файлы" => ("Recent files", "最近使用的文件"),
        "Недавние файлы отключены в Windows" => (
            "Recent files are disabled in Windows",
            "Windows 已禁用最近使用的文件",
        ),
        "Нет доступных значков" => ("No icons available", "没有可用的图标"),
        "Нет недавних файлов" => ("No recent files", "没有最近使用的文件"),
        "Нет открытых окон" => ("No open windows", "没有打开的窗口"),
        "Нет файла приложения" => {
            ("No application file available", "没有可用的应用程序文件")
        }
        "Нет ярлыка для запуска" => (
            "No shortcut is available to launch this app",
            "没有可用于启动该应用的快捷方式",
        ),
        "Ничего не найдено" => ("No results found", "未找到结果"),
        "Новое окно" => ("New window", "新建窗口"),
        "Новое окно инкогнито" => ("New Incognito window", "新建无痕窗口"),
        "Новое окно InPrivate" => ("New InPrivate window", "新建 InPrivate 窗口"),
        "Новое приватное окно" => ("New private window", "新建隐私窗口"),
        "Новости" => ("News", "新闻"),
        "Ножницы" => ("Snipping Tool", "截图工具"),
        "Ночной свет" => ("Night light", "夜间模式"),
        "Облако" => ("Cloud", "云存储"),
        "Обновить" => ("Refresh", "刷新"),
        "Обновить список  ·  F5" => ("Refresh list  ·  F5", "刷新列表  ·  F5"),
        "Обновления" => ("Updates", "更新"),
        "Окна" => ("Windows", "窗口"),
        "Окно" => ("Window", "窗口"),
        "Окно не принимает команду закрытия" => {
            ("The window won’t close", "窗口未接受关闭命令")
        }
        "Окно уже закрыто" => ("The window is already closed", "窗口已关闭"),
        "Окно уже закрыто или скрыто" => {
            ("The window is already closed or hidden", "窗口已关闭或隐藏")
        }
        "Отключить автоскрытие" => ("Turn off auto-hide", "关闭自动隐藏"),
        "Открепить от панели" => ("Unpin from taskbar", "从任务栏取消固定"),
        "Открепить от панели задач" => {
            ("Unpin from taskbar", "从任务栏取消固定")
        }
        "Открытые окна" => ("Open windows", "打开的窗口"),
        "Открыть" => ("Open", "打开"),
        "Открыть аудио или видео…" => {
            ("Open audio or video…", "打开音频或视频…")
        }
        "Открыть микшер громкости" => ("Open volume mixer", "打开音量合成器"),
        "Открыть окно" => ("Open window", "打开窗口"),
        "Открыть папку" => ("Open folder", "打开文件夹"),
        "Открыть плеер" => ("Open player", "打开播放器"),
        "Открыть уведомления" => ("Open notifications", "打开通知"),
        "Отпустите для переноса · Esc — отмена" => {
            ("Drop to move · Esc to cancel", "松开即可移动 · 按 Esc 取消")
        }
        "Очистить" => ("Clear", "清除"),
        "Панель задач" => ("Taskbar", "任务栏"),
        "Панель управления звуком" => ("Sound Control Panel", "声音控制面板"),
        "Папка" => ("Folder", "文件夹"),
        "Параметры" => ("Settings", "设置"),
        "Параметры ввода" => ("Typing settings", "输入设置"),
        "Параметры звука" => ("Sound settings", "声音设置"),
        "Расположение блоков" => ("Panel layout", "面板布局"),
        "Параметры клавиатуры" => ("Keyboard settings", "键盘设置"),
        "Параметры микрофона" => ("Microphone settings", "麦克风设置"),
        "Параметры панели задач" => ("Taskbar settings", "任务栏设置"),
        "Параметры уведомлений" => ("Notification settings", "通知设置"),
        "Параметры экрана" => ("Display settings", "显示设置"),
        "Параметры Bluetooth" => ("Bluetooth settings", "蓝牙设置"),
        "Параметры Wi-Fi" => ("Wi-Fi settings", "Wi-Fi 设置"),
        "Параметры Windows" => ("Windows Settings", "Windows 设置"),
        "Переключиться" => ("Switch to", "切换到"),
        "Переключиться на окно" => ("Switch to window", "切换到窗口"),
        "Переместить" => ("Move", "移动"),
        "Переместить влево" => ("Move left", "向左移动"),
        "Переместить вправо" => ("Move right", "向右移动"),
        "Переместить значок" => ("Move icon", "移动图标"),
        "Перетащите значок · ПКМ открывает меню" => (
            "Drag to move · Right-click for menu",
            "拖动可排序 · 右键打开菜单",
        ),
        "Перетащите приложение или ярлык программы" => (
            "Drop an app or its shortcut here",
            "将应用或其快捷方式拖到此处",
        ),
        "Питание" => ("Power", "电源"),
        "Питание и яркость" => ("Power and brightness", "电源和亮度"),
        "Повторите чуть позже" => ("Try again later", "请稍后重试"),
        "Погода" => ("Weather", "天气"),
        "Подключённые устройства" => ("Connected devices", "已连接的设备"),
        "Поиск" => ("Search", "搜索"),
        "Поиск в «Лунокрае»" => ("Search Lunokray", "在 Lunokray 中搜索"),
        "Поиск по открытым окнам" => ("Search open windows", "搜索打开的窗口"),
        "Показать в Dock" => ("Show in Dock", "在程序坞中显示"),
        "Показать рабочий стол" => ("Show desktop", "显示桌面"),
        "Показать скрытые значки" => ("Show hidden icons", "显示隐藏的图标"),
        "Показывать дату и время" => ("Show date and time", "显示日期和时间"),
        "Показывать секунды" => ("Show seconds", "显示秒数"),
        "Помощь" => ("Help", "帮助"),
        "Порядок значков не удалось сохранить" => {
            ("Couldn’t save the icon order", "无法保存图标顺序")
        }
        "Почта" => ("Mail", "邮件"),
        "Представление задач" => ("Task View", "任务视图"),
        "Предыдущие окна" => ("Previous windows", "上一组窗口"),
        "Приложение" => ("App", "应用"),
        "Приложение Windows" => ("Windows app", "Windows 应用"),
        "Приложения" => ("Apps", "应用"),
        "Проверяем значки…" => ("Checking icons…", "正在检查图标…"),
        "Проводник" => ("File Explorer", "文件资源管理器"),
        "Просмотр событий" => ("Event Viewer", "事件查看器"),
        "Пуск" => ("Start", "开始"),
        "Путешествия" => ("Travel", "旅行"),
        "Рабочий стол" => ("Desktop", "桌面"),
        "Радио" => ("Radio", "收音机"),
        "Развернуть" => ("Maximize", "最大化"),
        "Разрешения поиска" => ("Search permissions", "搜索权限"),
        "Расположение файла" => ("Open file location", "打开文件所在的位置"),
        "Режим просмотра" => ("Preview mode", "预览模式"),
        "Результат скопирован" => ("Result copied", "已复制结果"),
        "Рисование" => ("Drawing", "绘图"),
        "Свёрнуто" => ("Minimized", "已最小化"),
        "Свернуть" => ("Minimize", "最小化"),
        "Свернуть все окна" => ("Minimize all windows", "最小化所有窗口"),
        "Свойства" => ("Properties", "属性"),
        "Связь" => ("Connectivity", "连接"),
        "Сегодня" => ("Today", "今天"),
        "Сетевые подключения" => ("Network Connections", "网络连接"),
        "Сеть" => ("Network", "网络"),
        "Сеть и Интернет" => ("Network & internet", "网络和 Internet"),
        "Система" => ("System", "系统"),
        "Системные инструменты" => ("System tools", "系统工具"),
        "Системный трей" => ("System tray", "系统托盘"),
        "Скопировать результат" => ("Copy result", "复制结果"),
        "Скрывать панель автоматически" => {
            ("Automatically hide the taskbar", "自动隐藏任务栏")
        }
        "Скрыть дату и время" => ("Hide date and time", "隐藏日期和时间"),
        "Скрыть секунды" => ("Hide seconds", "隐藏秒数"),
        "Следующие окна" => ("Next windows", "下一组窗口"),
        "Служба ярлыков недоступна" => {
            ("Shortcut service unavailable", "快捷方式服务不可用")
        }
        "Сначала закройте диалог приложения" => {
            ("Close the app’s dialog box first", "请先关闭应用的对话框")
        }
        "Список недоступен" => ("List unavailable", "列表不可用"),
        "Список отключён" => ("List disabled", "列表已禁用"),
        "Стрелки для выбора    ·    Enter для перехода" => (
            "Arrow keys to select    ·    Enter to switch",
            "按方向键选择    ·    按 Enter 切换",
        ),
        "Студия" => ("Studio", "工作室"),
        "Схемы электропитания" => ("Power plans", "电源计划"),
        "Таймер" => ("Timer", "计时器"),
        "Текст" => ("Text", "文本"),
        "Темы блоков и цвет" => ("Section themes and colors", "分区主题和颜色"),
        "Терминал" => ("Terminal", "终端"),
        "Терминал (Администратор)" => ("Terminal (Admin)", "终端（管理员）"),
        "Терминал с правами администратора не открыт" => (
            "Couldn’t open Terminal as administrator",
            "无法以管理员身份打开终端",
        ),
        "У значка нет уникального номера" => {
            ("This icon has no unique ID", "此图标没有唯一标识")
        }
        "Уведомления" => ("Notifications", "通知"),
        "Управление дисками" => ("Disk Management", "磁盘管理"),
        "Управление компьютером" => ("Computer Management", "计算机管理"),
        "Управление окнами" => ("Manage windows", "管理窗口组"),
        "Управление окнами отключено в режиме проверки" => {
            (
                "Window controls are disabled in preview mode",
                "预览模式下已禁用窗口操作",
            )
        }
        "Управление окном" => ("Manage window", "管理窗口"),
        "Управление электропитанием" => ("Power Options", "电源选项"),
        "Установленные приложения" => ("Installed apps", "已安装的应用"),
        "Устранение неполадок" => ("Troubleshoot", "疑难解答"),
        "Файл больше недоступен" => {
            ("This file is no longer available", "此文件已不可用")
        }
        "Файл порядка значков трея недоступен" => (
            "The tray icon order file is unavailable",
            "托盘图标顺序文件不可用",
        ),
        "Файл приложения не найден" => {
            ("Application file not found", "找不到应用程序文件")
        }
        "Файлы" => ("Files", "文件"),
        "Фокусировка" => ("Focus", "专注"),
        "Фото" => ("Photos", "照片"),
        "Фотографии" => ("Photos", "照片"),
        "Центр мобильности" => ("Mobility Center", "移动中心"),
        "Часы" => ("Clock", "时钟"),
        "Часы и таймер" => ("Clock and timer", "时钟和计时器"),
        "Чат" => ("Chat", "聊天"),
        "Экономия заряда" => ("Battery saver", "节电模式"),
        "Экран" => ("Display", "显示"),
        "Язык и раскладка" => ("Language and keyboard layout", "语言和键盘布局"),
        "Язык и регион" => ("Language and region", "语言和区域"),
        "Glass и обои" => ("Glass and wallpaper", "玻璃效果和壁纸"),
        "Windows не различает этот значок. Переместите соседний" => {
            (
                "This icon has no unique ID. Move a neighboring icon instead.",
                "Windows 无法区分此图标，请移动相邻图标。",
            )
        }
        "Windows не разрешила переключиться на окно" => (
            "Windows prevented switching to this window",
            "Windows 阻止了窗口切换",
        ),
        _ => return None,
    })
}
