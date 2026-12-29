//! Media surfaces, audio routing, player errors and native dialog labels.
//! File names and media metadata bypass this table.
pub(super) fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    Some(match s {
        "У приложения нет звукового сеанса" => {
            ("No audio session for this app", "此应用没有音频会话")
        }
        "Не удалось изменить громкость приложения" => {
            ("Couldn't change app volume", "无法调节应用音量")
        }
        "Устройство вывода недоступно" => {
            ("Audio output unavailable", "音频输出设备不可用")
        }
        "Видеофайл" => ("Video file", "视频文件"),
        "Пауза" => ("Pause", "暂停"),
        "Мини-плеер" => ("Mini player", "迷你播放器"),
        "Видео" => ("Video", "视频"),
        "Вернуть в окно" => ("Return to window", "返回窗口"),
        "Открыть мини-плеер" => ("Open mini player", "打开迷你播放器"),
        "Медиа" => ("Media", "媒体"),
        "Медиаплеер" => ("Media player", "媒体播放器"),
        "Источник воспроизведения изменился" => {
            ("Playback source changed", "播放源已更改")
        }
        "Плеер не поддерживает эту команду" => (
            "This player doesn't support that action",
            "此播放器不支持该操作",
        ),
        "Плеер не отвечает" => ("Player not responding", "播放器无响应"),
        "Плеер Windows недоступен. Повторим подключение автоматически" => {
            (
                "Windows media unavailable. Retrying automatically.",
                "Windows 媒体服务不可用，稍后将自动重试。",
            )
        }
        "Ночная дорога" => ("Night Drive", "夜行"),
        "Демо Лунокрая" => ("Lunokray demo", "Lunokray 演示"),
        "В ожидании" => ("Idle", "待机"),
        "Продолжить" => ("Resume", "继续"),
        "Отключить повтор" => ("Turn off repeat", "关闭循环"),
        "Повторять видео" => ("Repeat video", "循环播放视频"),
        "Предыдущая серия" => ("Previous episode", "上一集"),
        "Предыдущий трек" => ("Previous track", "上一首"),
        "Следующая серия" => ("Next episode", "下一集"),
        "Следующий трек" => ("Next track", "下一首"),
        "Открыть аудио или видео" => ("Open audio or video", "打开音频或视频"),
        "Микшер громкости" => ("Volume mixer", "音量合成器"),
        "Закрыть" => ("Close", "关闭"),
        "Открыть музыку или видео" => {
            ("Open music or video", "打开音乐或视频")
        }
        "Картинка в картинке" => ("Picture in picture", "画中画"),
        "Музыка и видео" => ("Music and video", "音乐和视频"),
        "Выберите файл или видео из браузера" => (
            "Choose a file or a video in your browser",
            "选择本地文件或浏览器中的视频",
        ),
        "Видео с компьютера  ·  Мини-плеер" => {
            ("Local video  ·  Mini player", "本地视频  ·  迷你播放器")
        }
        "Видео с компьютера  ·  Воспроизведение" => {
            ("Local video  ·  Playing", "本地视频  ·  正在播放")
        }
        "Мини-плеер  ·  Пауза" => {
            ("Mini player  ·  Paused", "迷你播放器  ·  已暂停")
        }
        "Видео с компьютера  ·  Пауза" => {
            ("Local video  ·  Paused", "本地视频  ·  已暂停")
        }
        "Воспроизведение" => ("Playing", "正在播放"),
        "Позиция воспроизведения" => ("Playback position", "播放进度"),
        "−10 с" => ("−10 s", "−10 秒"),
        "+10 с" => ("+10 s", "+10 秒"),
        "Назад на 10 секунд" => ("Back 10 seconds", "后退 10 秒"),
        "Вперёд на 10 секунд" => ("Forward 10 seconds", "快进 10 秒"),
        "Вывод звука" => ("Audio output", "音频输出"),
        "По порядку" => ("Play in order", "顺序播放"),
        "Перемешать" => ("Shuffle", "随机播放"),
        "Повторять трек" => ("Repeat track", "单曲循环"),
        "Повторять всё" => ("Repeat all", "列表循环"),
        "Микшер" => ("Mixer", "合成器"),
        "Включить звук" => ("Unmute", "取消静音"),
        "Выключить звук" => ("Mute", "静音"),
        "Громкость" => ("Volume", "音量"),
        "В этой папке больше нет серий в эту сторону" => {
            ("No more episodes in this direction", "此方向已无其他剧集")
        }
        "Окно видео недоступно" => {
            ("Video window unavailable", "视频窗口不可用")
        }
        "С начала" => ("Restart", "从头播放"),
        "Открыть аудио или видео на компьютере" => {
            ("Open audio or video on this PC", "打开本机音频或视频")
        }
        "Открыть файл" => ("Open file", "打开文件"),
        "Показать все источники и выбрать плеер" => (
            "Show all sources and choose a player",
            "显示所有来源并选择播放器",
        ),
        "Выбрать видео из браузера для режима «Картинка в картинке»" => {
            (
                "Choose a browser video for picture in picture",
                "选择浏览器视频以使用画中画",
            )
        }
        "Открыть видео из браузера или плеера поверх других окон" => {
            (
                "Float a browser or player video over other windows",
                "让浏览器或播放器中的视频始终置顶",
            )
        }
        "Выбрать плеер" => ("Choose player", "选择播放器"),
        "Видео из браузера" => ("Browser video", "浏览器视频"),
        "Не удалось получить список устройств" => {
            ("Couldn't list audio devices", "无法获取设备列表")
        }
        "Устройство отключено" => ("Device disconnected", "设备已断开连接"),
        "Windows не разрешила сменить устройство" => (
            "Windows blocked the device change",
            "Windows 不允许切换设备",
        ),
        "Устройство вывода" => ("Output device", "输出设备"),
        "Микрофон" => ("Microphone", "麦克风"),
        "Динамики монитора" => ("Monitor speakers", "显示器扬声器"),
        "Наушники" => ("Headphones", "耳机"),
        "Колонки" => ("Speakers", "扬声器"),
        "Микрофон гарнитуры" => ("Headset microphone", "耳麦"),
        "Студийный микрофон" => ("Studio microphone", "录音麦克风"),
        "Встроенный микрофон" => ("Built-in microphone", "内置麦克风"),
        "Windows не ответила на запрос звука" => (
            "Windows audio service not responding",
            "Windows 音频服务无响应",
        ),
        "Назад" => ("Back", "返回"),
        "Звук" => ("Sound", "声音"),
        "Переключаем устройство…" => ("Switching device…", "正在切换设备…"),
        "Ищем устройства…" => ("Finding devices…", "正在查找设备…"),
        "Устройство ввода" => ("Input device", "输入设备"),
        "Устройство воспроизведения" => ("Playback device", "播放设备"),
        "Устройства не подключены" => ("No devices connected", "未连接设备"),
        "Подключите микрофон" => ("Connect a microphone", "请连接麦克风"),
        "Подключите наушники или колонки" => {
            ("Connect headphones or speakers", "请连接耳机或扬声器")
        }
        "Параметры" => ("Settings", "设置"),
        "Яндекс Браузер" => ("Yandex Browser", "Yandex 浏览器"),
        "Файл перемещён или удалён." => {
            ("The file was moved or deleted.", "文件已被移动或删除。")
        }
        "Проверьте доступ к файлу." => {
            ("Check your access to this file.", "请检查文件访问权限。")
        }
        "Файл повреждён или для него нет подходящего декодера." => {
            (
                "The file is damaged or its codec is missing.",
                "文件已损坏或缺少相应的解码器。",
            )
        }
        "Проверьте файл и поддержку его формата в Windows." => (
            "Check the file and its format support in Windows.",
            "请检查文件及 Windows 是否支持此格式。",
        ),
        "Не удалось открыть видео" => ("Couldn't open video", "无法打开视频"),
        "Нужен локальный файл" => ("Local file required", "需要本地文件"),
        "Сохраните видео на этом компьютере и откройте его снова." => {
            (
                "Save the video on this PC and reopen it.",
                "请将视频保存到本机后重新打开。",
            )
        }
        "Файл недоступен" => ("File unavailable", "文件不可用"),
        "Проверьте, остался ли файл в выбранной папке." => (
            "Check that the file is still in the selected folder.",
            "请检查所选文件夹中是否还有该文件。",
        ),
        "Выберите видеофайл" => ("Choose a video file", "选择视频文件"),
        "Подойдёт локальное видео, например MP4 с кодеком H.264." => {
            (
                "Choose a local video, such as an H.264 MP4 file.",
                "请选择本地视频，例如 H.264 编码的 MP4 文件。",
            )
        }
        "Файл пуст или недоступен" => {
            ("File is empty or unavailable", "文件为空或不可用")
        }
        "Выберите другое видео." => {
            ("Choose another video.", "请选择其他视频。")
        }
        "Не удалось открыть проигрыватель" => {
            ("Couldn't start the player", "无法启动播放器")
        }
        "Проверьте компоненты мультимедиа Windows." => (
            "Check your Windows media components.",
            "请检查 Windows 多媒体组件。",
        ),
        "Свернуть" => ("Minimize", "最小化"),
        "Картинка в картинке  ·  P" => {
            ("Picture in picture  ·  P", "画中画  ·  P")
        }
        "Развернуть" => ("Expand", "展开"),
        "Поверх окон  ·  P" => ("Float  ·  P", "置顶  ·  P"),
        "Загрузка серии…" => ("Loading episode…", "正在加载剧集…"),
        "Серия недоступна" => ("Episode unavailable", "该集不可用"),
        "Перемотка" => ("Seek", "调整进度"),
        "Пуск или пауза  ·  Пробел" => {
            ("Play or pause  ·  Space", "播放或暂停  ·  空格键")
        }
        "Предыдущая серия  ·  Page Up" => {
            ("Previous episode  ·  Page Up", "上一集  ·  Page Up")
        }
        "Следующая серия  ·  Page Down" => {
            ("Next episode  ·  Page Down", "下一集  ·  Page Down")
        }
        "Повтор  ·  R" => ("Repeat  ·  R", "循环播放  ·  R"),
        "−10 сек" => ("−10 s", "−10 秒"),
        "+10 сек" => ("+10 s", "+10 秒"),
        "Повтор" => ("Repeat", "循环播放"),
        "Пред. серия" => ("Prev. ep.", "上一集"),
        "След. серия" => ("Next ep.", "下一集"),
        "Без звука" => ("No audio", "无音频"),
        "Звук  ·  M" => ("Mute  ·  M", "静音  ·  M"),
        "Открываем видео…" => ("Opening video…", "正在打开视频…"),
        "Не получен ответ от декодера Windows." => (
            "The Windows decoder did not respond.",
            "Windows 解码器无响应。",
        ),
        "Видео · Лунокрай" => ("Video · Lunokray", "视频 · Lunokray"),
        "Лунокрай · Видео поверх окон" => {
            ("Lunokray · Floating video", "Lunokray · 悬浮视频")
        }
        "Выделите область видео мышью  ·  Esc — отмена" => (
            "Drag to select the video  ·  Esc to cancel",
            "拖动鼠标选择视频区域  ·  按 Esc 取消",
        ),
        "Выбрать область" => ("Select area", "选择区域"),
        "Откройте нужную вкладку, разверните окно браузера и снова выберите область видео." => {
            (
                "Open the video tab, maximize the browser and select the video area again.",
                "请打开视频标签页，将浏览器窗口最大化，然后重新选择视频区域。",
            )
        }
        "Выделите область побольше  ·  Esc — отмена" => (
            "Select a larger area  ·  Esc to cancel",
            "请扩大选择区域  ·  按 Esc 取消",
        ),
        "Выделите видео  ·  Esc — отмена" => {
            ("Select video  ·  Esc to cancel", "选择视频  ·  按 Esc 取消")
        }
        "Видео  ·  Лунокрай" => ("Video  ·  Lunokray", "视频  ·  Lunokray"),
        "Окно браузера скрыто" => ("Browser window hidden", "浏览器窗口已隐藏"),
        "Окно или вкладка изменились" => {
            ("Window or tab changed", "窗口或标签页已更改")
        }
        "Вы вернулись в браузер" => ("Back in the browser", "已返回浏览器"),
        "Предпросмотр недоступен" => ("Preview unavailable", "无法预览"),
        "Попробуйте встроенный режим браузера." => (
            "Try the browser's built-in mode.",
            "请尝试浏览器内置的画中画模式。",
        ),
        "Нажмите «Выбрать область»." => {
            ("Click “Select area”.", "请点击“选择区域”。")
        }
        "Откройте видимую вкладку с видео в поддерживаемом браузере и повторите выбор." => {
            (
                "Show the video tab in a supported browser and try again.",
                "请在受支持的浏览器中显示视频标签页，然后重新选择。",
            )
        }
        "Не удалось открыть окно поверх рабочего стола." => {
            ("Couldn't open a floating window.", "无法打开悬浮窗口。")
        }
        "Перейдите в нужную вкладку, разверните окно браузера и снова выберите область видео." => {
            (
                "Switch to the video tab, maximize the browser and select the video area again.",
                "请切换到视频标签页，将浏览器窗口最大化，然后重新选择视频区域。",
            )
        }
        "Лунокрай · Серии" => ("Lunokray · Episodes", "Lunokray · 剧集"),
        "Солнце над дюнами" => ("Sun Over the Dunes", "沙丘上的阳光"),
        "Тестовое видео" => ("Sample video", "示例视频"),
        "Море и звёздное небо" => ("Sea and Starlight", "大海与星空"),
        "Предыдущая" => ("Previous", "上一集"),
        "Следующая" => ("Next", "下一集"),
        "Укажите область с видео" => ("Select the video area", "选择视频区域"),
        "Превью недоступно" => ("Preview unavailable", "无法预览"),
        "Оставьте вкладку открытой" => {
            ("Keep the tab open", "请保持标签页打开")
        }
        "Браузер не передал изображение" => {
            ("No image from the browser", "浏览器未提供画面")
        }
        "Откройте вкладку с роликом для предпросмотра" => {
            ("Open the video tab for a preview", "打开视频标签页以预览")
        }
        "Выключить режим «Картинка в картинке»" => {
            ("Exit picture in picture", "退出画中画")
        }
        "Открыть в режиме «Картинка в картинке»" => {
            ("Open in picture in picture", "以画中画模式打开")
        }
        "Вернуть во вкладку" => ("Back to tab", "返回标签页"),
        "Вернуть видео во вкладку" => {
            ("Return video to tab", "将视频移回标签页")
        }
        "Открыть текущий ролик поверх окон" => {
            ("Float this video above other windows", "让当前视频始终置顶")
        }
        "Проверить источники" => ("Refresh sources", "刷新来源"),
        "Выбор окна" => ("Choose window", "选择窗口"),
        "Найдено видео" => ("Video found", "已找到视频"),
        "Сейчас играет" => ("Now playing", "正在播放"),
        "На паузе" => ("Paused", "已暂停"),
        "Переключить источник" => ("Switch source", "切换来源"),
        "Несколько совпадений. Выберите окно вручную." => (
            "Multiple matches. Choose a window.",
            "找到多个匹配项，请手动选择窗口。",
        ),
        "Браузер не открыл видео. Выберите область вручную." => {
            (
                "Video didn't open. Select the area manually.",
                "浏览器未打开视频，请手动选择区域。",
            )
        }
        "Для выбора области оставьте вкладку открытой" => (
            "Keep the tab open to select an area",
            "选择区域时请保持标签页打开",
        ),
        "Отключить область" => ("Stop area view", "停止显示区域"),
        "Выделить область" => ("Select area", "选择区域"),
        "Закрыть плавающее окно" => ("Close floating window", "关闭悬浮窗口"),
        "Выделить область окна вручную" => {
            ("Select part of the window manually", "手动选择窗口区域")
        }
        "Плееры" => ("Players", "播放器"),
        "Вернуться к автоматическому списку" => {
            ("Back to detected players", "返回自动检测的播放器列表")
        }
        "Открыть поверх окон" => ("Float video", "悬浮播放"),
        "Картинка в картинке в браузере" => {
            ("Browser picture in picture", "浏览器画中画")
        }
        "Отключить" => ("Turn off", "关闭"),
        "Область" => ("Area", "区域"),
        "Выделить область вручную" => {
            ("Select an area manually", "手动选择区域")
        }
        "Поиск плееров…" => ("Finding players…", "正在查找播放器…"),
        "Нет активного видео" => ("No active video", "没有正在播放的视频"),
        "Включите ролик в браузере." => {
            ("Play a video in your browser.", "请在浏览器中播放视频。")
        }
        "Плеер появится здесь автоматически." => (
            "The player will appear here automatically.",
            "播放器将自动显示在这里。",
        ),
        "Выбрать окно браузера вручную" => {
            ("Choose a browser window", "手动选择浏览器窗口")
        }
        "Открыть список окон для показа области" => (
            "Choose a window to select a video area",
            "选择窗口以指定视频区域",
        ),
        "Открыть видеофайл" => ("Open video file", "打开视频文件"),
        "Открыть файл в мини-плеере" => {
            ("Open file in mini player", "在迷你播放器中打开文件")
        }
        "Выключить" => ("Turn off", "关闭"),
        "В браузере" => ("In browser", "在浏览器中"),
        "Переключить режим «Картинка в картинке»" => {
            ("Toggle picture in picture", "切换画中画模式")
        }
        "Все окна" => ("All windows", "所有窗口"),
        "Слишком большой текст" => ("Lyrics are too long", "歌词过长"),
        "Слишком много строк" => ("Too many lines", "歌词行数过多"),
        "Нет строк с отметками времени" => {
            ("No timestamped lines found", "未找到带时间戳的歌词")
        }
        "Файл больше 256 КБ" => ("File exceeds 256 KB", "文件大于 256 KB"),
        "Сохраните файл в UTF-8" => {
            ("Save the file as UTF-8", "请将文件保存为 UTF-8 编码")
        }
        "Выберите файл .lrc" => ("Choose an .lrc file", "选择 .lrc 文件"),
        "Не удалось открыть файл" => ("Couldn't open file", "无法打开文件"),
        "Открыть текст песни" => ("Open lyrics", "打开歌词"),
        "Текст с отметками времени" => ("Synced lyrics", "同步歌词"),
        "Не удалось открыть диалог" => {
            ("Couldn't open file picker", "无法打开文件选择器")
        }
        "LRCLIB сейчас недоступен" => ("LRCLIB unavailable", "LRCLIB 暂不可用"),
        "Нет текста с подходящим временем" => {
            ("No matching synced lyrics", "没有匹配的同步歌词")
        }
        "Демо" => ("Demo", "演示"),
        "Скрыть текст" => ("Hide lyrics", "隐藏歌词"),
        "Текст песни" => ("Lyrics", "歌词"),
        "Не удалось загрузить текст" => {
            ("Couldn't load lyrics", "无法加载歌词")
        }
        "Файл LRC" => ("LRC file", "LRC 文件"),
        "Текст загружен в плеер" => ("Lyrics loaded", "歌词已加载"),
        "Ищем текст в LRCLIB…" => ("Searching LRCLIB…", "正在 LRCLIB 中搜索歌词…"),
        "Назад к тексту" => ("Back to lyrics", "返回歌词"),
        "Выбрать локальный файл с отметками времени" => (
            "Choose a local file with synced lyrics",
            "选择本地同步歌词文件",
        ),
        "Открыть файл .lrc" => ("Open .lrc file", "打开 .lrc 文件"),
        "На lrclib.net будут отправлены" => (
            "The artist and song title will be sent",
            "将向 lrclib.net 发送",
        ),
        "исполнитель и название этой песни." => (
            "to lrclib.net for this search.",
            "本次查询的歌手和歌曲名称。",
        ),
        "Найти текст только для этой песни" => {
            ("Find lyrics for this song only", "仅搜索这首歌的歌词")
        }
        "Найти в LRCLIB" => ("Search LRCLIB", "在 LRCLIB 中搜索"),
        "Нужны строки с отметками времени." => {
            ("Lyrics need timestamps.", "歌词需要包含时间戳。")
        }
        "Файл останется на компьютере." => {
            ("The file stays on this PC.", "文件将保留在本机上。")
        }
        "Выбрать другой текст" => ("Choose different lyrics", "选择其他歌词"),
        "Заменить" => ("Replace", "替换"),
        "Перейти к этой строке" => ("Jump to this line", "跳到此行"),
        _ => return None,
    })
}
