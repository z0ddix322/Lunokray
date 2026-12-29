# Build and test Lunokray 2.9.0

[Project](../README.md) · [User guide](guide.md) · [Windows 11 behavior](windows-11.md) · [Privacy](privacy.md)

## Build on Windows x64

Use the Rust GNU toolchain for `x86_64-pc-windows-gnu` with MinGW-w64 and `windres.exe` on your `PATH`. The crate uses the Rust 2024 edition. The Windows build script embeds the application manifest and icon and uses D3DCompile to compile the vertex, scene and snow shaders in `src/scenery.hlsl`.

Run these commands in PowerShell from the repository root with the x64 GNU toolchain selected.

```powershell
rustc --version --verbose
Get-Command windres.exe
cargo build --release --locked -j 1
```

Check that the reported host is `x86_64-pc-windows-gnu`. With Cargo's default target directory, the release binary is `target\release\Lunokray.exe`. If you use an explicit Cargo target, look under the matching target triple. The lockfile pins dependency versions. Add `--offline` if the required dependencies are already cached.

The release ZIP contains `Lunokray.exe`, this repository's `docs/guide.md` renamed to `Guide.md`, and `THIRD-PARTY-NOTICES.txt` at the archive root. The executable is also distributed separately. Leave the optional `review` feature off for release builds.

## Check the source

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -j 1 -- -D warnings
cargo test --locked --all-features -j 1 -- --test-threads=1
```

Some tests need a Windows desktop and Media Foundation. The ten-second `tests/fixtures/motion.mp4` fixture contains a moving colored square and silence. Read each ignored test's requirements before running it individually. These tests can require specific hardware, test apps or local fixtures.

## Render sample menus without replacing the taskbar

The preview uses sample data and renders offscreen. It leaves the Windows taskbar and sign-in settings alone. Allow several hundred megabytes for images, intermediate files and the JSON report. Use a fresh output directory for each run.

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

A passing report returns no rows from these three filters. Inspect the images as well. The report covers clicks, transitions, interrupted animations, partial redraws and rendering at multiple DPI scales.

For language checks, set `LUNOKRAY_PREVIEW_LANGUAGE` in the preview process's environment to `en`, `zh-CN`, `ru` or `system`. The default preview is Russian. A normal launch uses the profile's display-language setting. Check long translated labels, date formats and user-entered names in all three languages.

## Exercise native windows in isolation

For mouse capture, DWM thumbnails and real window transitions, build with the `review` feature. Run the test from a separate working directory.

```powershell
cargo build --locked --features review -j 1
$dir = Join-Path $env:TEMP ("Lunokray-windows-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
$exe = Join-Path $PWD 'target\debug\Lunokray.exe'
$run = Start-Process -FilePath $exe -ArgumentList '--check-ui' -WorkingDirectory $dir -WindowStyle Hidden -Wait -PassThru
if ($run.ExitCode -ne 0) { throw "Window test failed" }
Get-Content -LiteralPath (Join-Path $dir 'acceptance.txt') -Encoding UTF8
```

The private desktop test also opens the menu on a real layered window, checks right and left clicks in sequence and verifies mouse capture is released. It stops before invoking any Shell action. The optional `--check-menu` switch tests listener startup, desktop geometry, initial render and shutdown with event interception disabled.

The `--check-ui` check creates temporary windows on a separate noninteractive Win32 desktop. Secondary-display scenarios require a second physical display. Sample renders cannot establish whether a browser exposes a particular player command, whether a monitor supports brightness control or whether Windows grants notification access.

## Source map

| Area | Files |
| --- | --- |
| Startup, recovery and multiple displays | `src/main.rs`, `src/shell.rs`, `src/displays.rs` |
| Launcher, pins, app menus, file drops and icon order | `src/apps.rs`, `src/apps/`, `src/drop_target.rs`, `src/displays/drops.rs` |
| Hotkeys, focus, taskbar controls and tray | `src/keys.rs`, `src/taskbar/`, `src/tray/` |
| Languages, display options and pointer schemes | `src/i18n.rs`, `src/i18n/`, `src/personal.rs`, `src/pointers.rs` |
| Workspaces and layouts | `src/workspaces.rs`, `src/workspaces/` |
| Optional desktop menus | `src/desktop_menu.rs`, `src/desktop_menu/` |
| Rendering, sizing, panel styles and window animation | `src/draw.rs`, `src/layout.rs`, `src/sizing.rs`, `src/sizing/`, `src/themes.rs`, `src/window_fx.rs` |
| Live wallpaper | `src/wallpaper.rs`, `src/scenery.hlsl` |
| Audio devices, media sessions and video | `src/sound.rs`, `src/outputs.rs`, `src/video.rs`, `src/browser.rs` |
| Calendar, reminders and notifications | `src/planner.rs`, `src/notices.rs`, `src/banner.rs` |
| Render previews and native window checks | `src/verify.rs`, `src/acceptance.rs` |
