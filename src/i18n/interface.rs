//! Shared interface strings. Text supplied by the user bypasses this table.
pub(super) fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    Some(match s {
        "Предпросмотр" => ("Preview", "预览"),
        "Сила" => ("Strength", "强度"),
        "Волна плеера" => ("Player wave", "播放器波浪"),
        "Цвета и сила волны" => ("Wave colors and strength", "波浪颜色与强度"),
        "Палитра" => ("Palette", "色板"),
        "Прилив" => ("Tide", "潮汐"),
        "Аврора" => ("Aurora", "极光"),
        "Неон" => ("Neon", "霓虹"),
        "Огонь" => ("Ember", "火焰"),
        "Своя" => ("Custom", "自定义"),
        "Градиент" => ("Gradient", "渐变"),
        "Один цвет" => ("Solid color", "纯色"),
        "Сбросить" => ("Reset", "重置"),
        "Сбросить палитру и силу волны" => {
            ("Reset wave colors and strength", "重置波浪颜色和强度")
        }
        "Яркость и насыщенность" => {
            ("Brightness and saturation", "亮度与饱和度")
        }
        "Оттенок волны" => ("Wave hue", "波浪色调"),
        "Dock" => ("Dock", "程序坞"),
        "Dock и эффекты" => ("Dock and effects", "程序坞与动效"),
        "Волна по краю плеера" => ("Liquid player border", "播放器波浪边框"),
        "Сила волны" => ("Wave intensity", "波浪强度"),
        "Звук с выхода Windows, без микрофона" => (
            "Windows output audio only. No microphone.",
            "仅分析 Windows 输出声音，不使用麦克风",
        ),
        "Для волны включите «Плавные переходы»" => (
            "Turn on smooth transitions to animate the wave",
            "请开启平滑过渡以显示波浪动画",
        ),
        "Включите «Музыка и видео на панели»" => (
            "Turn on music and video on the bar",
            "请开启任务栏上的音乐和视频",
        ),
        "Кнопка полки на панели" => {
            ("File shelf button", "在任务栏上显示文件架")
        }
        "Увеличивать соседние значки" => {
            ("Magnify nearby icons", "放大相邻图标")
        }
        "Окна на панелях" => ("Windows on taskbars", "任务栏上的窗口"),
        "Главный и свой" => ("Primary and local", "主屏与所在屏幕"),
        "Только свои" => ("This display only", "仅所在屏幕"),
        "Закреплённые значки видны на всех экранах" => (
            "Pinned apps appear on all displays",
            "所有屏幕都显示固定的应用",
        ),
        "Просмотр файлов по пробелу" => {
            ("Preview files with Space", "按空格键预览文件")
        }
        "Полка файлов" => ("File shelf", "文件架"),
        "Перетащите файлы на кнопку полки в Dock" => (
            "Drop files on the shelf button in the Dock",
            "将文件拖到程序坞的文件架按钮上",
        ),
        "Выберите «На полку» в меню файла" => (
            "Right-click a file and choose Add to shelf",
            "右键点击文件，选择添加到文件架",
        ),
        "Перетащите файлы сюда" => ("Drop files here", "将文件拖到此处"),
        "Полка" => ("Shelf", "文件架"),
        "Звук и устройства" => ("Audio devices", "音频设备"),
        "Быстрые действия" => ("Quick actions", "快捷操作"),
        "Открыть полку" => ("Open shelf", "打开文件架"),
        "Проигрыватель не активен" => {
            ("No active player", "当前没有播放内容")
        }
        "Выберите видеофайл" => ("Choose a video", "选择视频文件"),
        "Просмотр недоступен. Повторите включение" => (
            "Preview unavailable. Turn it off and on to retry",
            "无法预览，请关闭后重试",
        ),
        "Поверх окон" => ("Overlay windows", "在窗口上方显示"),
        "Развёрнутые окна займут весь экран за панелью" => (
            "Maximized windows extend behind the bar",
            "最大化的窗口将延伸至任务栏下方",
        ),
        "Приложения  ·  Win" => ("Apps  ·  Win", "应用  ·  Win"),
        "Поиск Windows" => ("Windows Search", "Windows 搜索"),
        "Поиск и вычисления" => ("Search and math", "搜索和计算"),
        "Представление задач  ·  Win + Tab" => {
            ("Task view  ·  Win + Tab", "任务视图  ·  Win + Tab")
        }
        "Виджеты  ·  Win + W" => ("Widgets  ·  Win + W", "小组件  ·  Win + W"),
        "Устройство вывода недоступно" => {
            ("No audio output available", "音频输出设备不可用")
        }
        "Звук выключен" => ("Muted", "已静音"),
        "Колесо меняет громкость" => {
            ("Scroll to adjust volume", "滚动调整音量")
        }
        "Сменить раскладку" => ("Switch keyboard layout", "切换键盘布局"),
        "Сегодня и быстрый доступ" => {
            ("Today and shortcuts", "今天与快捷方式")
        }
        "Календарь · ПКМ для настройки часов" => (
            "Calendar · Right-click to set the clock",
            "日历 · 右键设置时钟",
        ),
        "Показать таймер" => ("Show timer", "显示计时器"),
        "Запрашиваем яркость экрана" => {
            ("Reading display brightness", "正在读取屏幕亮度")
        }
        "Изменить яркость этого экрана жестом или колесом" => {
            (
                "Drag or scroll to adjust this display",
                "拖动或滚动调整此屏幕的亮度",
            )
        }
        "Открыть параметры экрана Windows" => {
            ("Open Windows display settings", "打开 Windows 显示设置")
        }
        "Перетащите регулятор или прокрутите колесо" => {
            ("Drag the dial or scroll", "拖动旋钮或滚动鼠标滚轮")
        }
        "Яркость" => ("Brightness", "亮度"),
        "Чтение…" => ("Reading…", "读取中…"),
        "Экран Windows" => ("Display", "显示设置"),
        "Выключить или включить звук" => ("Toggle mute", "静音或取消静音"),
        "Устройства воспроизведения" => ("Playback devices", "播放设备"),
        "Параметры экрана Windows" => {
            ("Windows display settings", "Windows 显示设置")
        }
        "Ночь" => ("Night", "夜间"),
        "Ночной свет в параметрах Windows" => {
            ("Windows night light settings", "Windows 夜间模式设置")
        }
        "В полёте" => ("Airplane", "飞行模式"),
        "Режим в самолёте в параметрах Windows" => {
            ("Windows airplane mode", "Windows 飞行模式设置")
        }
        "Снимок" => ("Snip", "截图"),
        "Выделить область экрана" => {
            ("Capture part of the screen", "截取屏幕区域")
        }
        "Блокировка" => ("Lock", "锁定"),
        "Блокировка компьютера с подтверждением" => {
            ("Lock this PC after confirmation", "确认后锁定电脑")
        }
        "Вывод звука, микрофон и микшер" => {
            ("Output, microphone and mixer", "输出、麦克风和混音器")
        }
        "Заряд, экран и параметры питания" => {
            ("Battery, display and power", "电量、显示和电源设置")
        }
        "Вид" => ("Look", "外观"),
        "Настроить «Лунокрай»" => ("Customize Lunokray", "自定义 Lunokray"),
        "Закрыть  ·  Esc" => ("Close  ·  Esc", "关闭  ·  Esc"),
        "Рабочие наборы" => ("Workspaces", "工作区"),
        "Планов на сегодня пока нет" => {
            ("Nothing planned for today", "今天暂无计划")
        }
        "Мой день" => ("My day", "我的一天"),
        "Осталось на сегодня" => ("Left today", "今日剩余"),
        "Задачи на сегодня" => ("Today’s tasks", "今日任务"),
        "Занято памяти" => ("Memory used", "已用内存"),
        "ГБ" => ("GB", "GB"),
        "Место на диске" => ("Disk space", "磁盘空间"),
        "ГБ свободно" => ("GB free", "GB 可用"),
        "Заметки и поиск" => ("Search notes", "搜索笔记"),
        "Календарь и задачи" => ("Calendar and tasks", "日历和任务"),
        "Таймер и секундомер" => ("Timer and stopwatch", "计时器和秒表"),
        "Посчитать" => ("Calculate", "计算"),
        "Открыть загрузки" => ("Open Downloads", "打开下载文件夹"),
        "Клавиши" => ("Shortcuts", "快捷键"),
        "Горячие клавиши" => ("Keyboard shortcuts", "键盘快捷键"),
        "Управление" => ("Controls", "操作"),
        "Показать штатную панель" => {
            ("Show the Windows taskbar", "显示 Windows 任务栏")
        }
        "Показать панель Windows на 16 секунд" => (
            "Show Windows taskbar for 16 seconds",
            "显示 Windows 任务栏 16 秒",
        ),
        "Лаванда" => ("Lavender", "薰衣草"),
        "Небо" => ("Sky", "天空蓝"),
        "Мята" => ("Mint", "薄荷绿"),
        "Лайм" => ("Lime", "青柠绿"),
        "Абрикос" => ("Apricot", "杏色"),
        "Коралл" => ("Coral", "珊瑚色"),
        "Роза" => ("Rose", "玫瑰色"),
        "Лёд" => ("Ice", "冰蓝"),
        "Вид и поведение" => ("Look and behavior", "外观和行为"),
        "Выбрать тему отдельного блока или всей панели" => (
            "Style a single panel or all panels",
            "单独设置面板或全部应用",
        ),
        "Свои темы" => ("Custom", "自定义"),
        "Язык, курсор и меню рабочего стола" => {
            ("Language, pointer and desktop menu", "语言、指针和桌面菜单")
        }
        "Язык и интерфейс" => ("Language and interface", "语言和界面"),
        "Цвет и прозрачность" => ("Color and transparency", "颜色与透明度"),
        "Размеры и отступы" => ("Size and spacing", "大小与间距"),
        "Скруглённые капсулы" => ("Rounded blocks", "圆角胶囊"),
        "Плавные переходы" => ("Animations", "动画效果"),
        "Музыка и видео на панели" => ("Media on the bar", "在任务栏显示媒体"),
        "Секунды на часах" => ("Show seconds", "时钟显示秒数"),
        "Автоскрытие у нижнего края" => {
            ("Hide at the bottom edge", "在底部自动隐藏")
        }
        "Скрывать в полноэкранном режиме" => {
            ("Hide for full-screen apps", "全屏时隐藏")
        }
        "Win открывает приложения" => {
            ("Win opens the launcher", "按 Win 打开启动器")
        }
        "Запускать при входе" => ("Start at sign-in", "登录时启动"),
        "Подведите курсор к нижнему краю, чтобы показать панель" => {
            (
                "Move the pointer to the bottom edge to show the bar",
                "将指针移至屏幕底部以显示任务栏",
            )
        }
        "Скрывать на экране с полноэкранным видео или игрой" => {
            (
                "Hide on the display playing full-screen video or games",
                "在全屏播放视频或运行游戏的屏幕上隐藏",
            )
        }
        "Сменить характер анимации" => {
            ("Change animation style", "切换动画风格")
        }
        "Спокойно" => ("Gentle", "柔和"),
        "Динамично" => ("Dynamic", "动感"),
        "Пружина" => ("Spring", "弹性"),
        "Панель" => ("Taskbar", "任务栏"),
        "Кнопки и поведение панели задач" => {
            ("Taskbar buttons and behavior", "任务栏按钮和行为")
        }
        "Жесты и сочетания клавиш" => {
            ("Gestures and keyboard shortcuts", "手势和键盘快捷键")
        }
        "Выйти" => ("Quit", "退出"),
        "Закрыть «Лунокрай» и вернуть панель Windows" => (
            "Quit Lunokray and restore the Windows taskbar",
            "退出 Lunokray 并恢复 Windows 任务栏",
        ),
        "Меню приложений" => ("App launcher", "应用启动器"),
        "Открыть меню" => ("Open launcher", "打开启动器"),
        "Временно показать Windows" => {
            ("Show Windows briefly", "暂时显示 Windows 任务栏")
        }
        "Выйти из «Лунокрая»" => ("Quit Lunokray", "退出 Lunokray"),
        "Выключено" => ("Off", "已关闭"),
        "Потяните блок в сторону, чтобы изменить порядок." => {
            (
                "Drag a block sideways to change its position.",
                "横向拖动板块可更改顺序。",
            )
        }
        "Колесо над значком меняет громкость приложения." => {
            (
                "Scroll over an app icon to adjust its volume.",
                "在图标上滚动可调整应用音量。",
            )
        }
        "Правый щелчок по значку открывает список окон." => {
            (
                "Right-click an icon to see its windows.",
                "右键单击图标可查看窗口。",
            )
        }
        "Восстановить порядок блоков" => {
            ("Reset block order", "重置板块顺序")
        }
        "Вернуть исходный порядок блоков" => {
            ("Restore the original block order", "恢复初始板块顺序")
        }
        "Все" => ("All", "全部"),
        "Вся панель" => ("Entire bar", "整个任务栏"),
        "Весь блок приложений" => ("All app panels", "全部应用面板"),
        "Меню приложения" => ("App menu", "应用菜单"),
        "Весь блок медиа" => ("All media panels", "全部媒体面板"),
        "Плеер" => ("Player", "播放器"),
        "Весь системный блок" => ("All system panels", "全部系统面板"),
        "Подключения" => ("Connections", "连接"),
        "Оформление" => ("Appearance", "外观"),
        "Весь блок часов" => ("All clock panels", "全部时钟面板"),
        "Графит" => ("Graphite", "石墨"),
        "Север" => ("Arctic", "北极"),
        "Слива" => ("Plum", "梅紫"),
        "Янтарь" => ("Amber", "琥珀"),
        "Хвоя" => ("Pine", "松绿"),
        "Чернила" => ("Ink", "墨色"),
        "Поиск приложений" => ("Search apps", "搜索应用"),
        "Проверить список дел" => ("Review tasks", "查看任务"),
        "Таймер на 25 минут" => ("25-minute timer", "25 分钟计时器"),
        "Ночной город" => ("City lights", "城市夜景"),
        "Среда" => ("Wednesday", "星期三"),
        "15% от 249" => ("15% of 249", "249 的 15%"),
        "Что оформить" => ("Choose a panel", "选择面板"),
        "Всё" => ("All", "全部"),
        "Весь Пуск" => ("All apps", "全部应用"),
        "Все медиа" => ("All media", "全部媒体"),
        "Все часы" => ("All clocks", "全部时钟"),
        "Меню" => ("Menu", "菜单"),
        "Счёт" => ("Math", "计算"),
        "Трей" => ("Tray", "托盘"),
        "Лента" => ("Feed", "通知"),
        "Точкой отмечены меню со своей темой" => (
            "Dots mark panels with their own theme",
            "圆点代表已单独设置主题的面板",
        ),
        "Темы блоков" => ("Panel styles", "面板样式"),
        "Вперёд" => ("Next", "下一个"),
        "Выбрать блок или меню из списка" => (
            "Choose a block or panel from the list",
            "从列表选择板块或面板",
        ),
        "Использовать кадр выбранных обоев под меню" => (
            "Use the selected wallpaper behind panels",
            "用所选壁纸作为面板背景",
        ),
        "Обои на фоне меню" => ("Wallpaper backdrop", "壁纸背景"),
        "Заменить также отдельные темы блоков?" => {
            ("Replace individual styles too?", "同时替换单独设置的样式？")
        }
        "Применение заменит отдельные темы блоков" => (
            "This will replace individual panel styles",
            "将替换单独设置的面板样式",
        ),
        "Одна тема для всех блоков и меню" => (
            "One style for every block and panel",
            "所有板块和面板使用相同样式",
        ),
        "Отдельно настроенные меню сохранят свой вид" => (
            "Individually styled panels will keep their look",
            "单独设置的面板将保留原有样式",
        ),
        "Тема изменится только в этом меню" => {
            ("Only this panel will change", "仅更改当前面板")
        }
        "Да, ко всем" => ("Yes, all", "确认全部"),
        "Применить ко всем" => ("Apply to all", "应用到全部"),
        "Применить" => ("Apply", "应用"),
        "Стандартная" => ("Default", "默认"),
        "Как у блока" => ("Inherit", "跟随板块"),
        "Песня" => ("Song", "歌曲"),
        "Подключено" => ("Connected", "已连接"),
        "Параметры подключения" => ("Connection settings", "连接设置"),
        "Нет подключения к интернету" => {
            ("No internet connection", "无互联网连接")
        }
        "Bluetooth  ·  Подключено" => ("Bluetooth  ·  Connected", "蓝牙  ·  已连接"),
        "Включён" => ("On", "已开启"),
        "Выключен" => ("Off", "已关闭"),
        "Параметры устройств" => ("Device settings", "设备设置"),
        "От сети" => ("Plugged in", "已接电源"),
        "Аккумулятора нет" => ("No battery", "无电池"),
        "Идёт зарядка" => ("Charging", "充电中"),
        "От электросети" => ("Plugged in", "已接通电源"),
        "От аккумулятора" => ("On battery", "使用电池"),
        "Нет данных о заряде" => ("Battery level unavailable", "无法获取电量"),
        "Яркость этого экрана" => ("Display brightness", "此屏幕亮度"),
        "Запрашиваем яркость…" => ("Reading brightness…", "正在读取亮度…"),
        "Параметры энергосбережения" => {
            ("Energy saver settings", "节能设置")
        }
        "Экран и сон" => ("Screen and sleep", "屏幕和睡眠"),
        "Время отключения экрана и сна" => {
            ("Screen and sleep timeouts", "屏幕关闭和睡眠时间")
        }
        "Тёплые оттенки и расписание в Windows" => (
            "Warm colors and schedule in Windows",
            "在 Windows 中设置暖色和计划",
        ),
        "Заблокировать" => ("Lock", "锁定"),
        "Сначала появится подтверждение" => {
            ("You’ll be asked to confirm", "需要先确认")
        }
        "Параметры питания" => ("Power settings", "电源设置"),
        "Открыть настройки Windows" => {
            ("Open Windows settings", "打开 Windows 设置")
        }
        "Заблокировать компьютер?" => ("Lock this PC?", "锁定此电脑？"),
        "Приложения останутся открыты." => {
            ("Your apps will stay open.", "应用将保持打开状态。")
        }
        "Для возврата понадобится вход в Windows." => {
            ("Sign in to Windows to resume.", "请登录 Windows 继续使用。")
        }
        "Сеть и интернет" => ("Network and internet", "网络和 Internet"),
        "Включить" => ("Turn on", "开启"),
        "Проверка…" => ("Checking…", "检查中…"),
        "Потребуется подтверждение" => {
            ("Confirmation required", "需要确认")
        }
        "Windows может запросить доступ" => {
            ("Windows may ask for permission", "Windows 可能会请求授权")
        }
        "Соединение с сетью прервётся" => {
            ("This network will disconnect", "网络将断开连接")
        }
        "Устройства Bluetooth отключатся" => {
            ("Bluetooth devices will disconnect", "蓝牙设备将断开连接")
        }
        "Управление через параметры Windows" => {
            ("Manage in Windows settings", "在 Windows 设置中管理")
        }
        "Сети Wi-Fi" => ("Wi-Fi networks", "Wi-Fi 网络"),
        "Выбрать сеть в Windows" => {
            ("Choose a network in Windows", "在 Windows 中选择网络")
        }
        "Режим в самолёте" => ("Airplane mode", "飞行模式"),
        "Беспроводные соединения Windows" => {
            ("Windows wireless connections", "Windows 无线连接")
        }
        "Параметры сети" => ("Network settings", "网络设置"),
        "Настройки подключения Windows" => {
            ("Windows connection settings", "Windows 连接设置")
        }
        "Вывод звука и микрофон" => ("Output and microphone", "输出和麦克风"),
        "Выбрать устройство в «Лунокрае»" => {
            ("Choose a device in Lunokray", "在 Lunokray 中选择设备")
        }
        "Добавить устройство" => ("Add a device", "添加设备"),
        "Сопряжение и управление в Windows" => (
            "Pair and manage devices in Windows",
            "在 Windows 中配对和管理设备",
        ),
        "Все устройства" => ("All devices", "所有设备"),
        "Подключённые устройства Windows" => {
            ("Connected devices in Windows", "Windows 已连接设备")
        }
        "Откройте настройки беспроводных устройств Windows" => {
            (
                "Open Windows wireless settings",
                "打开 Windows 无线设备设置",
            )
        }
        "Не удалось открыть управление устройством" => {
            ("Could not open device controls", "无法打开设备控制")
        }
        "Windows не удалось заблокировать экран" => {
            ("Windows could not lock the screen", "Windows 无法锁定屏幕")
        }
        "5 ГГц" => ("5 GHz", "5 GHz"),
        "Дом" => ("Home", "家"),
        "Wi-Fi  ·  5 ГГц" => ("Wi-Fi  ·  5 GHz", "Wi-Fi  ·  5 GHz"),
        "Полярное сияние" => ("Aurora", "极光"),
        "Закат" => ("Sunset", "日落"),
        "Сапфир" => ("Sapphire", "蓝宝石"),
        "Снег" => ("Snow", "雪景"),
        "Фон Windows" => ("Windows wallpaper", "Windows 壁纸"),
        "Эффект стекла и живой рабочий стол" => {
            ("Glass and live wallpaper", "玻璃效果和动态壁纸")
        }
        "Эффект стекла" => ("Glass", "玻璃效果"),
        "Лёгкое" => ("Light", "轻盈"),
        "Баланс" => ("Balanced", "均衡"),
        "Плотное" => ("Dense", "浓郁"),
        "Живой рабочий стол" => ("Live wallpaper", "动态壁纸"),
        "Сияние" => ("Aurora", "极光"),
        "Падающий снег" => ("Falling snow", "飘雪"),
        "Изменить скорость снега" => ("Change snowfall speed", "更改飘雪速度"),
        "Медленно" => ("Slow", "慢"),
        "Обычно" => ("Normal", "正常"),
        "Быстро" => ("Fast", "快"),
        "По кругу · без звука" => ("Loop · muted", "循环 · 静音"),
        "Фотография · по размеру экрана" => {
            ("Photo · fill screen", "照片 · 填充屏幕")
        }
        "Запустить обои" => ("Play wallpaper", "播放壁纸"),
        "Приостановить обои" => ("Pause wallpaper", "暂停壁纸"),
        "Выбрать видео или изображение с компьютера" => (
            "Choose a video or image from this PC",
            "选择此电脑上的视频或图片",
        ),
        "Добавить свои" => ("Add your own", "添加自己的壁纸"),
        "Выбрать из своей коллекции" => {
            ("Choose from your library", "从收藏中选择")
        }
        "Фото заполняет экран с сохранением пропорций" => (
            "Fill the screen without distorting the photo",
            "照片等比例填充屏幕",
        ),
        "Под игрой или развёрнутым окном анимация на паузе" => {
            (
                "Pauses behind games and maximized windows",
                "游戏或最大化窗口覆盖时暂停动画",
            )
        }
        "Мои обои" => ("My wallpapers", "我的壁纸"),
        "Добавьте любимые обои" => ("Add a wallpaper", "添加壁纸"),
        "Видео или картинку с компьютера" => (
            "Choose a video or image on this PC",
            "选择此电脑上的视频或图片",
        ),
        "Файл недоступен · повторить" => {
            ("File unavailable · Retry", "文件不可用 · 重试")
        }
        "На рабочем столе" => ("On desktop", "桌面壁纸"),
        "Видео · без звука" => ("Video · muted", "视频 · 静音"),
        "Изображение" => ("Image", "图片"),
        "Убрать из списка, оставив файл на диске" => (
            "Remove from the list and keep the original file",
            "从列表移除并保留原始文件",
        ),
        "Выбрать файл с компьютера" => {
            ("Choose a file from this PC", "从此电脑选择文件")
        }
        "Добавить свои обои" => ("Add a wallpaper", "添加自己的壁纸"),
        "Крестик убирает обои из списка. Файл остаётся на диске" => {
            (
                "Removing an item keeps the file on disk",
                "移除列表项不会删除磁盘上的文件",
            )
        }
        "Выравнивание" => ("Alignment", "对齐"),
        "Слева" => ("Left", "左侧"),
        "По центру" => ("Center", "居中"),
        "Группировать окна" => ("Combine windows", "合并窗口"),
        "Всегда" => ("Always", "始终"),
        "При заполнении" => ("When full", "任务栏已满时"),
        "Никогда" => ("Never", "从不"),
        "При нажатии на группу — миниатюры" => {
            ("Show thumbnails on group click", "点击分组时显示缩略图")
        }
        "Панель на всех экранах" => {
            ("Show on all displays", "在所有显示器上显示")
        }
        "Скрыт" => ("Hidden", "隐藏"),
        "Скрыто" => ("Hidden", "隐藏"),
        "Кнопка виджетов Windows" => ("Windows Widgets button", "Windows 小组件按钮"),
        "Показать рабочий стол в правом углу" => {
            ("Show desktop in right corner", "点击右下角显示桌面")
        }
        "Счётчики на значках" => ("App badges", "应用角标"),
        "Подсветка событий приложений" => {
            ("Flash app icons for alerts", "应用通知时闪烁图标")
        }
        "Колокольчик" => ("Notification bell", "通知铃铛"),
        "Устройства и специальные возможности" => {
            ("Devices and accessibility", "设备和辅助功能")
        }
        "Не удалось вызвать команду Windows. Отпустите клавиши и повторите." => {
            (
                "Windows shortcut unavailable. Release the keys and try again.",
                "Windows 快捷键不可用。请松开按键后重试。",
            )
        }
        "Экранная клавиатура" => ("On-Screen Keyboard", "屏幕键盘"),
        "Открыть  ·  Win + Ctrl + O" => {
            ("Open  ·  Win + Ctrl + O", "打开  ·  Win + Ctrl + O")
        }
        "Сенсорная клавиатура" => ("Touch keyboard", "触摸键盘"),
        "Показать или настроить" => ("Show or configure", "显示或设置"),
        "Виртуальный тачпад" => ("Virtual touchpad", "虚拟触摸板"),
        "Открыть сенсорную панель или включить её значок в Windows" => {
            (
                "Open the touchpad or enable its icon in Windows",
                "打开触摸板或在 Windows 中启用其图标",
            )
        }
        "Меню пера" => ("Pen menu", "笔菜单"),
        "Открыть меню пера или включить его значок в Windows" => {
            (
                "Open the pen menu or enable its icon in Windows",
                "打开笔菜单或在 Windows 中启用其图标",
            )
        }
        "Специальные возможности" => ("Accessibility", "辅助功能"),
        "Размер текста, контраст и диктор" => (
            "Text size, contrast and Narrator",
            "文本大小、对比度和讲述人",
        ),
        "Настроить сеансы и уведомления" => {
            ("Configure sessions and notifications", "设置会话和通知")
        }
        "Безопасное извлечение" => ("Safely remove hardware", "安全删除硬件"),
        "Выбрать устройство в Windows" => {
            ("Choose a device in Windows", "在 Windows 中选择设备")
        }
        "Доступ приложений к камере" => {
            ("Camera access for apps", "应用的摄像头访问权限")
        }
        "Доступ приложений к микрофону" => {
            ("Microphone access for apps", "应用的麦克风访问权限")
        }
        "Геоданные" => ("Location", "位置"),
        "Доступ приложений к местоположению" => {
            ("Location access for apps", "应用的位置访问权限")
        }
        "Разрешения приложений" => ("App permissions", "应用权限"),
        "Нажмите Win + U для открытия специальных возможностей" => {
            (
                "Press Win + U to open Accessibility",
                "按 Win + U 打开辅助功能",
            )
        }
        "Показать сенсорную клавиатуру" => {
            ("Show touch keyboard", "显示触摸键盘")
        }
        "Виртуальная сенсорная панель" => {
            ("Virtual touchpad", "虚拟触摸板")
        }
        "Сенсорная панель" => ("Touchpad", "触摸板"),
        "Безопасное извлечение устройств и дисков" => {
            ("Safely remove hardware and drives", "安全删除硬件和驱动器")
        }
        "Безопасное извлечение устройств и носителей" => (
            "Safely remove hardware and eject media",
            "安全删除硬件并弹出媒体",
        ),
        "Включите сенсорную клавиатуру в значках панели Windows" => {
            (
                "Turn on the touch keyboard icon in the Windows taskbar",
                "在 Windows 任务栏设置中启用触摸键盘图标",
            )
        }
        "Включите виртуальную сенсорную панель в значках Windows" => {
            (
                "Turn on the virtual touchpad icon in Windows",
                "在 Windows 任务栏设置中启用虚拟触摸板图标",
            )
        }
        "Включите меню пера в значках панели Windows" => (
            "Turn on the pen menu icon in the Windows taskbar",
            "在 Windows 任务栏设置中启用笔菜单图标",
        ),
        "Выберите съёмный диск и нажмите «Извлечь»" => (
            "Select a removable drive and choose Eject",
            "选择可移动驱动器，然后点击“弹出”",
        ),
        "Не удалось открыть инструмент Windows" => (
            "Could not open this Windows tool",
            "无法打开此 Windows 工具",
        ),
        "Буфер обмена занят" => ("Clipboard is busy", "剪贴板正忙"),
        "Не удалось открыть приложение" => {
            ("Could not open this app", "无法打开此应用")
        }
        "Источник изменился. Выберите видео ещё раз." => (
            "The source changed. Select the video again.",
            "来源已更改。请重新选择视频。",
        ),
        "Выделенная область уже закрыта" => {
            ("The selected area has closed", "所选区域已关闭")
        }
        "Не удалось открыть выделение" => {
            ("Could not open this selection", "无法打开所选区域")
        }
        "Не удалось сохранить настройки" => {
            ("Could not save settings", "无法保存设置")
        }
        "Не удалось изменить автозапуск" => {
            ("Could not change startup settings", "无法更改启动设置")
        }
        "Источник изменился. Выберите плеер ещё раз" => (
            "The source changed. Select the player again.",
            "来源已更改。请重新选择播放器。",
        ),
        "Плеер не подтвердил переключение" => {
            ("The player did not confirm the change", "播放器未确认切换")
        }
        "Видео изменилось. Нажмите ещё раз" => (
            "The video changed. Click again.",
            "视频已更改。请再次点击。",
        ),
        "Плеер не предлагает следующую серию" => (
            "This player has no next episode action",
            "此播放器不支持下一集",
        ),
        "Плеер не предлагает предыдущую серию" => (
            "This player has no previous episode action",
            "此播放器不支持上一集",
        ),
        "Откройте вкладку с сериалом для переключения серий" => {
            (
                "Open the series tab to switch episodes",
                "请打开剧集标签页以切换剧集",
            )
        }
        "Монитор не отвечает" => ("Display not responding", "显示器无响应"),
        "Яркость недоступна" => ("Brightness unavailable", "亮度不可用"),
        "Нет связи" => ("Disconnected", "未连接"),
        "Экран не найден" => ("Display not found", "找不到显示器"),
        "Несколько экранов в режиме повтора" => {
            ("Displays are mirrored", "正在复制显示器")
        }
        "Проверьте DDC/CI в меню монитора" => (
            "Check DDC/CI in your monitor’s menu",
            "检查显示器菜单中的 DDC/CI",
        ),
        "Не удалось изменить яркость" => {
            ("Could not change brightness", "无法更改亮度")
        }
        "Повторите настройку яркости" => {
            ("Try adjusting brightness again", "请再次调整亮度")
        }
        "Недостоверный ответ монитора" => {
            ("Invalid display response", "显示器响应无效")
        }
        "2,4 ГГц" => ("2.4 GHz", "2.4 GHz"),
        "6 ГГц" => ("6 GHz", "6 GHz"),
        "2,4 и 5 ГГц" => ("2.4 and 5 GHz", "2.4 和 5 GHz"),
        "2,4 и 6 ГГц" => ("2.4 and 6 GHz", "2.4 和 6 GHz"),
        "5 и 6 ГГц" => ("5 and 6 GHz", "5 和 6 GHz"),
        "2,4, 5 и 6 ГГц" => ("2.4, 5 and 6 GHz", "2.4、5 和 6 GHz"),
        "Windows не сообщает яркость экрана" => (
            "Windows can’t read display brightness",
            "Windows 无法读取屏幕亮度",
        ),
        "Windows не меняет яркость экрана" => (
            "Windows can’t adjust display brightness",
            "Windows 无法调整屏幕亮度",
        ),
        "Используется фон Windows" => {
            ("Using Windows wallpaper", "正在使用 Windows 壁纸")
        }
        "Файл недоступен. Выберите другой в «Мои обои»" => (
            "File unavailable. Choose another in My wallpapers",
            "文件不可用。请在“我的壁纸”中选择其他文件",
        ),
        "На части экранов снег недоступен" => (
            "Snow is unavailable on some displays",
            "部分屏幕无法显示飘雪",
        ),
        "Не удалось открыть файл. Выберите другой" => (
            "Can’t open this file. Choose another.",
            "无法打开此文件。请另选文件。",
        ),
        "Ожидание рабочего стола Windows" => {
            ("Waiting for the Windows desktop", "正在等待 Windows 桌面")
        }
        "Не удалось запустить обои" => {
            ("Could not start wallpaper", "无法启动壁纸")
        }
        "Анимация приостановлена" => ("Animation paused", "动画已暂停"),
        "Рабочий стол закрыт окнами" => {
            ("Covered by windows", "桌面被窗口遮挡")
        }
        "Анимация на подключённых экранах" => (
            "Animating on connected displays",
            "在已连接的显示器上播放动画",
        ),
        "Изображение на рабочем столе" => ("Desktop image", "桌面图片"),
        "Анимация включена" => ("Animation on", "动画已开启"),
        "Подготовка обоев…" => ("Preparing wallpaper…", "正在准备壁纸…"),
        "Настройка рабочего стола" => {
            ("Setting up the desktop", "正在设置桌面")
        }
        "Занято" => ("In use", "已占用"),
        "Ctrl + Alt + Пробел" => ("Ctrl + Alt + Space", "Ctrl + Alt + 空格"),
        "Устройство включено" => ("Device turned on", "设备已开启"),
        "Устройство выключено" => ("Device turned off", "设备已关闭"),
        "Не удалось переключить. Проверьте параметры Windows" => {
            (
                "Could not switch. Check Windows settings.",
                "无法切换。请检查 Windows 设置。",
            )
        }
        "Значок трея больше недоступен" => (
            "This tray icon is no longer available",
            "此托盘图标已不可用",
        ),
        "Не удалось вернуть это видео во вкладку" => (
            "Could not return video to its tab",
            "无法将视频返回到标签页",
        ),
        "Для этого видео команда PiP недоступна" => {
            ("PiP is unavailable for this video", "此视频不支持画中画")
        }
        "Не удалось включить PiP. В плеере доступна «Область»" => {
            (
                "PiP unavailable. Try Select area in the player.",
                "无法开启画中画。请尝试播放器中的“选择区域”。",
            )
        }
        "Панель Windows на 16 секунд   ·   Ctrl + Alt + F10 для возврата" => {
            (
                "Windows taskbar for 16 seconds   ·   Ctrl + Alt + F10 to return",
                "显示 Windows 任务栏 16 秒   ·   按 Ctrl + Alt + F10 返回",
            )
        }
        "Не удалось сохранить порядок значков" => {
            ("Could not save icon order", "无法保存图标顺序")
        }
        "Язык интерфейса" => ("Display language", "显示语言"),
        "Компактные островки" => ("Compact islands", "紧凑岛式布局"),
        "Сеть и звук" => ("Network and sound", "网络和声音"),
        "Сеть, звук и заряд батареи" => {
            ("Network, sound and battery", "网络、声音和电量")
        }
        "Меню рабочего стола" => ("Desktop context menu", "桌面右键菜单"),
        "Shift + F10 открывает меню Windows" => (
            "Shift + F10 opens the Windows menu",
            "按 Shift + F10 打开 Windows 菜单",
        ),
        "Курсоры Лунокрая" => ("Lunokray pointers", "Lunokray 指针"),
        "Наводите указатель на образцы" => {
            ("Hover over the samples", "将鼠标悬停在示例上")
        }
        "Наведите курсор на образец" => {
            ("Hover over a pointer to try it", "将鼠标悬停在指针上预览")
        }
        "Приложения и расположение окон" => {
            ("Apps and window layouts", "应用和窗口布局")
        }
        "Сейчас доступно меню Windows" => (
            "The Windows menu is available instead",
            "当前可用 Windows 菜单",
        ),
        "Как в Windows" => ("Follow Windows", "跟随 Windows"),
        "Подтвердить" => ("Confirm", "确认"),
        "Лунокрай" => ("Lunokray", "Lunokray"),
        "Отключить" => ("Turn off", "关闭"),
        "Наушники" => ("Headphones", "耳机"),
        "Курсоры во всей Windows" => ("Use across Windows", "在整个 Windows 中使用"),
        "Только пока работает Лунокрай" => {
            ("Only while Lunokray is running", "仅在 Lunokray 运行时生效")
        }
        "Курсоры Windows не изменены" => {
            ("Windows pointers unchanged", "未更改 Windows 指针")
        }
        "Временно недоступно" => ("Temporarily unavailable", "暂不可用"),
        "Меню рабочего стола и файлов" => {
            ("Desktop and file menus", "桌面和文件菜单")
        }
        "Указатели во всей Windows" => {
            ("Use across Windows", "在整个 Windows 中使用")
        }
        "Включить во всей Windows?" => {
            ("Use across Windows?", "在整个 Windows 中使用？")
        }
        "Схема вернётся при выходе" => ("Restored on exit", "退出时还原"),
        "Изменить курсоры Windows?" => {
            ("Change Windows pointers?", "更改 Windows 指针？")
        }
        "Только в Лунокрае" => ("Only in Lunokray", "仅在 Lunokray 中"),
        "Настройки" => ("Settings", "设置"),
        "Настроить" => ("Customize", "自定义"),
        "Сменить тему" => ("Change style", "更改样式"),
        "Темы" => ("Styles", "样式"),
        "Изменить раскладку" => ("Change keyboard layout", "切换键盘布局"),
        "Спокойный" => ("Gentle", "柔和"),
        "Включено" => ("On", "已开启"),
        "Свернуть" => ("Minimize", "最小化"),
        "Проверка панели" => ("Taskbar preview", "任务栏预览"),
        "Управление звуком" => ("Sound controls", "声音控制"),
        "На всех экранах" => ("All displays", "所有显示器"),
        "Параметры" => ("Settings", "设置"),
        "Заряд" => ("Battery", "电量"),
        "Все приложения" => ("All apps", "所有应用"),
        "Таймер завершён  ·  15:00" => {
            ("Timer finished  ·  15:00", "计时结束  ·  15:00")
        }
        "17:30  ·  Прогулка у реки" => {
            ("17:30  ·  Riverside walk", "17:30  ·  河边散步")
        }
        "Фото" => ("Photos", "照片"),
        "Закат — Фото" => ("Sunset — Photos", "日落 — 照片"),
        "Применить везде" => ("Use everywhere", "应用到全部"),
        "Применить здесь" => ("Use here", "在此使用"),
        "Весь интерфейс" => ("All panels", "全部面板"),
        "Питание от сети" => ("AC power", "外接电源"),
        "Отмена" => ("Cancel", "取消"),
        "Подтвердить смену указателей" => {
            ("Confirm pointer change", "确认更换指针")
        }
        "При выходе вернутся прежние указатели" => (
            "Your previous pointers return on exit",
            "退出后恢复原有指针",
        ),
        "Галерея стилей" => ("Panel styles", "面板样式"),
        "Мягкие формы и круглые регуляторы" => {
            ("Soft shapes and circular dials", "柔和轮廓和圆形旋钮")
        }
        "Чёткие линии и компактные списки" => {
            ("Crisp lines and compact lists", "清晰线条和紧凑列表")
        }
        "Цветные плитки и вертикальные шкалы" => {
            ("Color tiles and vertical sliders", "彩色磁贴和垂直滑块")
        }
        "Крупные кнопки и мягкая сирень" => {
            ("Large buttons in soft lilac", "淡紫色大按钮")
        }
        "Крупные цифры и тёплые оттенки" => {
            ("Bold numbers and warm tones", "醒目数字和暖色调")
        }
        "Изумрудные тона и широкие шкалы" => {
            ("Emerald tones and wide sliders", "翠绿色调和宽滑块")
        }
        "Тёмный фон и строгая типографика" => {
            ("High contrast and simple type", "高对比度和简洁字体")
        }
        "Открыть панель" => ("Open panel", "打开面板"),
        "Тема применена ко всем панелям" => {
            ("Style applied to every panel", "样式已应用到全部面板")
        }
        "Окна" => ("Windows", "窗口"),
        "Видео" => ("Video", "视频"),
        _ => return None,
    })
}
