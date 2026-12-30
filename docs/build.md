# Build and test Lunokray 2.12.0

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

The release ZIP contains `Lunokray.exe`, `Guide.md`, `privacy.md`, `LICENSE` and `THIRD-PARTY-NOTICES.txt` at the archive root. The `media` folder contains the guide illustrations. The bundled privacy page links to the tagged source on GitHub. The executable is also distributed separately. Leave the optional `review` feature off for release builds.

## Check the source

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -j 1 -- -D warnings
cargo test --locked --all-features -j 1 -- --test-threads=1
```

Some tests need a Windows desktop and Media Foundation. The ten-second `tests/fixtures/motion.mp4` fixture contains a moving colored square and silence. Read each ignored test's requirements before running it individually. These tests can require specific hardware, test apps or local fixtures.

## Check the 2.12 interactions

These optional tests render a disposable panel. They use a synthetic application catalogue, tray, sample text and notifications. They do not need a capture of your desktop. Each test expects a new output directory.

```powershell
$env:LUNOKRAY_PREVIEW_LANGUAGE = 'ru'
$env:LUNOKRAY_REVIEW_COMPACT = '1'
foreach ($case in 'verify::edition::walkthrough', 'verify::edition::retained_motion', 'verify::render_ui_regression') {
    $env:LUNOKRAY_PREVIEW_DIR = Join-Path $env:TEMP ("Lunokray-check-" + [guid]::NewGuid())
    cargo test --locked --jobs 1 -- $case --exact --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "Failed $case" }
}
```

The walkthrough exercises drag, group editing, both launcher modes, the split layout, clipboard controls, tray visibility and all six notification positions. The motion test compares retained frames against full redraws at five display scales. Set the preview language to `en` or `zh` for the other interface languages.

The optional video walkthrough uses a local copy of FFmpeg with libx264. It streams synthetic frames to the encoder and produces a silent MP4. Choose `en`, `ru` or `zh-CN` to match captions and interface language. Set `LUNOKRAY_GUIDE_SCALE` to `2` or `3` for a higher-resolution render with the same layout. For editing, set `LUNOKRAY_GUIDE_LAYER` to `1` to export a transparent QuickTime Animation layer with premultiplied alpha instead.

```powershell
$env:LUNOKRAY_PREVIEW_LANGUAGE = 'en'
$env:LUNOKRAY_PREVIEW_DIR = Join-Path $env:TEMP ("Lunokray-video-" + [guid]::NewGuid())
$env:LUNOKRAY_GUIDE_FFMPEG = (Get-Command ffmpeg -CommandType Application | Select-Object -First 1).Source
cargo test --locked --jobs 1 -- verify::reel::walkthrough_video --exact --ignored --nocapture --test-threads=1
```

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

On the private desktop, the test opens a real layered window, checks 12 right clicks in one spot followed by a left click, and verifies that mouse capture is released. It exercises a separate Explorer view with two temporary files and one folder. Check `private-folder-test.txt` for `PASS` and `private-hit.json` for three unique selections and zero refusals. The test selects each item by its label, preserves a multiple selection when clicking its members and clears it for the background menu. It never invokes a file command.

For a read-only check on the interactive desktop, run the review build with `--check-menu` in an empty working directory. Inspect `desktop-route.json` for desktop icon and background hits. To include an open File Explorer tab, set the process variable `LUNOKRAY_MENU_FIXTURE` to the absolute path of a test directory already open in that tab. The additional `explorer-route.json` report distinguishes direct list queries from exposed screen points. A covered window can still return direct hits. The check leaves interception disabled, does not move the cursor or change the selection, and does not display a menu.

After actual clicks, run `Lunokray.exe --status` and inspect `DesktopClicks` in `health.json`. `Desktop` and `Explorer` count presses by location. Compare `Claimed`, `Released`, `Shown` and `Fallbacks`. `FileMenus` counts menus shown for selections in either location. `Reasons` breaks down fallbacks without recording filenames. Repeated clicks on a visible menu can count as `Dismissed`. `Responding` indicates that the current listener has received input. `Recoveries` counts restarts after missed motion.

For a desktop icon drag, compare `DragRequests`, `DragSources`, `DragPopups` and `DragShown`. A popup count of zero is normal when Explorer cancels without showing its own menu. The private window test uses a separate native popup with no file commands. Inspect `drag-popup.txt` for the verified owner, the return value and the cancellation time.

The `--check-ui` check creates temporary windows on a separate noninteractive Win32 desktop. Secondary-display scenarios require a second physical display. Sample renders cannot establish whether a browser exposes a particular player command, whether a monitor supports brightness control or whether Windows grants notification access.

## Source map

| Area | Files |
| --- | --- |
| Rails, joins, input language and placement editor | `src/clusters.rs`, `src/arrangement/controls.rs`, `src/islands.rs`, `src/graphics/joins.rs` |
| Startup, recovery and multiple displays | `src/main.rs`, `src/shell.rs`, `src/displays.rs` |
| Launcher, pins, app menus, file drops and icon order | `src/apps.rs`, `src/apps/`, `src/drop_target.rs`, `src/displays/drops.rs` |
| Hotkeys, focus, taskbar controls and tray | `src/keys.rs`, `src/taskbar/`, `src/tray/` |
| Languages, display options and pointer schemes | `src/i18n.rs`, `src/i18n/`, `src/personal.rs`, `src/pointers.rs` |
| Workspaces and layouts | `src/workspaces.rs`, `src/workspaces/` |
| Desktop and File Explorer menus | `src/desktop_menu.rs`, `src/desktop_menu/` |
| Rendering, sizing, panel styles and window animation | `src/draw.rs`, `src/layout.rs`, `src/sizing.rs`, `src/sizing/`, `src/panel_color.rs`, `src/panel_color/`, `src/themes.rs`, `src/window_fx.rs` |
| Live wallpaper | `src/wallpaper.rs`, `src/scenery.hlsl` |
| Audio devices, media sessions and video | `src/sound.rs`, `src/outputs.rs`, `src/video.rs`, `src/browser.rs` |
| Calendar, reminders and notifications | `src/planner.rs`, `src/notices.rs`, `src/banner.rs` |
| Render previews and native window checks | `src/verify.rs`, `src/acceptance.rs` |

### Large selection check

In a fresh test directory, set LUNOKRAY_REVIEW_LARGE_SELECTION=1 for one run of the review build with --check-ui. The private ExplorerBrowser fixture creates 654 sample items, selects 653, checks three repeated hits, then replaces one item. Check private-large-selection.json for ok and changedRejected. This test operates on its own sample directory on the private desktop.
