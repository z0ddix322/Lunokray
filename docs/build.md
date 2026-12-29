# Сборка и проверка

[К проекту](../README.md) · [Инструкция](../Памятка.md) · [Поведение в Windows](windows-11.md)

## Окружение

Сборка 2.7.0 проверялась на Windows 11 x64 с Rust 1.101.0 под **x86_64-pc-windows-gnu**. Нужен **windres.exe** из MinGW-w64 в PATH. Скрипт `build.rs` собирает ресурсы Windows и компилирует три программы HLSL из `src/scenery.hlsl` через системный D3DCompile.

В PowerShell из корня проекта с установленным набором Rust GNU выполните

```powershell
rustc --version --verbose
Get-Command windres.exe
cargo build --release --locked -j 1
```

При стандартной конфигурации Cargo файл появится в `target\release\Lunokray.exe`. Если рабочий набор Rust имеет другую архитектуру, укажите набор GNU для x64 и соответствующий компоновщик. Зависимости зафиксированы в `Cargo.lock`. Для уже заполненного локального кэша доступен флаг `--offline`.

## Тесты

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -j 1 -- -D warnings
cargo test --locked --all-features -j 1 -- --test-threads=1
```

Некоторые тесты используют настоящий оконный стол Windows и Media Foundation. В `tests/fixtures/motion.mp4` находится десятисекундный тестовый ролик с цветным квадратом и тишиной. Отдельные тесты с пометкой `ignored` зависят от устройств, тестовых программ или конкретных данных. Запускайте их по имени, изучив требования в исходниках.

## Проверка интерфейса без замены панели

Следующая команда отрисовывает тестовые окна и меню с демонстрационными данными. Она не включает автозапуск, не скрывает системную панель и не захватывает изображение рабочего стола. Подготовьте пустую папку и несколько сотен мегабайт свободного места.

```powershell
$dir = Join-Path $env:TEMP ("Lunokray-preview-" + [guid]::NewGuid())
$exe = Join-Path $PWD 'target\release\Lunokray.exe'
$run = Start-Process -FilePath $exe -ArgumentList ('--preview "' + $dir + '"') -WindowStyle Hidden -Wait -PassThru
if ($run.ExitCode -ne 0) { throw "Preview failed" }
$result = Get-Content -LiteralPath (Join-Path $dir 'render.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$result.clicks | Where-Object { !$_.clicked -or !$_.ok }
$result.frames | Where-Object { !$_.same -or $_.diff_alpha -ne 0 }
$result.interruptions | Where-Object { !$_.ok -or $_.drift_px -ge 0.01 }
```

При успешной проверке три фильтра возвращают пустой результат. В папке остаются кадры и отчёт с данными о переходах, частичной перерисовке, кликах, прерывании анимаций и работе на разных масштабах.

## Изолированные окна

Для проверки настоящих окон, захвата мыши и миниатюр DWM соберите отладочный вариант с возможностями проверки. Запускайте его из отдельной рабочей директории.

```powershell
cargo build --locked --features review -j 1
$dir = Join-Path $env:TEMP ("Lunokray-windows-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
$exe = Join-Path $PWD 'target\debug\Lunokray.exe'
$run = Start-Process -FilePath $exe -ArgumentList '--check-ui' -WorkingDirectory $dir -WindowStyle Hidden -Wait -PassThru
if ($run.ExitCode -ne 0) { throw "Window test failed" }
Get-Content -LiteralPath (Join-Path $dir 'acceptance.txt') -Encoding UTF8
```

Тест создаёт отдельный неинтерактивный рабочий стол Win32 и временные окна. Сценарий дополнительных физических дисплеев выполняется только при наличии второго монитора. Обычная сборка для распространения не включает `--features review`.

## Карта проекта

| Путь | Назначение |
| --- | --- |
| `src/main.rs`, `src/shell.rs`, `src/displays.rs` | Жизненный цикл, восстановление Windows, дополнительные мониторы |
| `src/apps/`, `src/drop_target.rs`, `src/displays/drops.rs` | Приложения, окна, OLE, закрепления, меню, порядок значков |
| `src/keys.rs`, `src/taskbar/`, `src/tray/` | Сочетания, фокус, системный трей |
| `src/draw.rs`, `src/layout.rs`, `src/window_fx.rs` | Отрисовка, геометрия, анимация окон |
| `src/wallpaper.rs`, `src/scenery.hlsl` | Сцены рабочего стола и их анимация |
| `src/sound.rs`, `src/outputs.rs`, `src/video.rs`, `src/browser.rs` | Устройства, медиасеансы и видео |
| `src/verify.rs`, `src/acceptance.rs` | Тестовый рендер и оконные сценарии |
