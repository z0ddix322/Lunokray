pub(super) fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    Some(match s {
        "Сортировка" => ("Sort by", "排序方式"),
        "Обновить" => ("Refresh", "刷新"),
        "Вставить" => ("Paste", "粘贴"),
        "Создать" => ("New", "新建"),
        "Свойства папки" => ("Folder properties", "文件夹属性"),
        "Параметры экрана" => ("Display settings", "显示设置"),
        "Персонализация" => ("Personalize", "个性化"),
        "Настроить Лунокрай" => ("Customize Lunokray", "自定义 Lunokray"),
        "Меню Windows" => ("Windows menu", "Windows 菜单"),
        "Крупные значки" => ("Large icons", "大图标"),
        "Обычные значки" => ("Medium icons", "中等图标"),
        "Мелкие значки" => ("Small icons", "小图标"),
        "Автоматически" => ("Auto arrange icons", "自动排列图标"),
        "Выровнять по сетке" => ("Align icons to grid", "将图标与网格对齐"),
        "Имя" => ("Name", "名称"),
        "Размер" => ("Size", "大小"),
        "Тип элемента" => ("Item type", "项目类型"),
        "Дата изменения" => ("Date modified", "修改日期"),
        "Папку" => ("Folder", "文件夹"),
        "Текстовый документ" => ("Text document", "文本文档"),
        "Другие типы файлов" => ("More file types", "更多文件类型"),
        "Вырезать" => ("Cut", "剪切"),
        "Копировать" => ("Copy", "复制"),
        "Переименовать" => ("Rename", "重命名"),
        "Удалить" => ("Delete", "删除"),
        "Открыть" => ("Open", "打开"),
        "Открыть с помощью" => ("Open with", "打开方式"),
        "Свойства" => ("Properties", "属性"),
        "Отмена" => ("Cancel", "取消"),
        "Удалить выбранное?" => ("Delete selection?", "删除所选项目？"),
        "Новая папка" => ("New folder", "新建文件夹"),
        "Новый текстовый документ.txt" => {
            ("New text document.txt", "新建文本文档.txt")
        }
        _ => return None,
    })
}
