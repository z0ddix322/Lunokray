# How Lunokray 2.10.8 uses your data

[Project](../README.md) · [User guide](guide.md) · [Windows 11 behavior](windows-11.md)

Lunokray runs under your Windows account. You can use the bar without creating an account or signing in to an online service.

## Local files

The profile lives in `%LOCALAPPDATA%\Lunokray`. You can paste that path into File Explorer.

| File or directory | What it holds |
| --- | --- |
| `preferences.json` | Display language, panel styles, per-block colors and transparency, sizes and spacing, panel behavior, pointer and desktop menu options, notification preferences, and paths to selected wallpaper files |
| `app-pins.json`, `Shortcuts\` | Pinned apps, app identifiers and copies of supported shortcuts. A shortcut can contain launch arguments. |
| `icon-order.json`, `tray-order.json` | Ordering for app and tray icons |
| `workspaces.json` | Workspace names, shortcut and mute settings, executable paths or Windows app IDs, and saved window positions, states, display names, work areas and DPI |
| `planner.json`, `planner.json.bak` | Notes, tasks, reminders, timer settings and a local backup |
| `health.json` | Local diagnostics about the version, bar processes, displays, module status, rendering and session counters for desktop menu input, delivery recovery, menus shown and Windows fallbacks |
| `startup-error.txt` | An error report if startup fails |

File paths can include your Windows user name and folder names. Keep the profile private. Before reporting a bug, remove personal details from any screenshots or excerpts you share. Paths to apps, media and wallpapers can change when you move to another PC.

## Windows integration

- **Launcher and Dock.** Lunokray reads installed apps, supported File Explorer pins, icons and open windows. Window titles support search, previews and unread counts for some apps. Choosing **Recent files** asks Windows for the selected app's recent documents. Changes to Lunokray pins stay in the local profile.
- **Workspaces.** You decide which apps to add and when to record a layout. A layout snapshot records geometry for ordinary windows. It excludes document names, browser URLs, window captions and command-line arguments. Temporary window and process identifiers help match windows during the session. A workspace can start the selected programs and reposition matching windows. Those programs control their own session recovery.
- **Keyboard and mouse.** **Win opens the launcher** enables Win and supported taskbar shortcuts. Lunokray does not keep a keystroke history. The optional **Desktop and file menus** feature checks the list under the pointer and the current selection on the desktop or in File Explorer. It verifies the active tab and folder before running a command. Paste availability uses the clipboard format. Only an explicit paste asks the Shell to transfer files. For a large selection the Shell supplies a temporary list of item identifiers in memory. This comparison does not read or replace your clipboard. The start point of a drag stays in memory during the gesture. Right-clicking during a drag checks the original icon and selection before offering its menu. A listener checks for missed pointer events by comparing one temporary cursor sample in memory. Its status counters contain no click locations, filenames, selections or keys.
- **File search.** The background worker reads local names and metadata only during a search. Queries and folder listings stay in memory. A small directory cache is discarded when you clear or leave search. Opening a result explicitly hands its path to Windows.
- **Pointers.** The shared option in **Look and behavior → Pointers** requires confirmation. Lunokray keeps copies of the original shared shapes in the guard process while the option is active and restores them on exit. The saved Windows pointer scheme stays intact.
- **Work area.** By default the guard reserves a strip of the current desktop on each managed monitor. It tracks the previous work area and releases the strip on pause, exit or **Overlay windows**. When this changes, the guard checks the visible edges of maximized windows and adjusts the height of those that matched the previous work area. Diagnostics record counts per monitor without window titles.
- **Taskbar and sign-in.** Lunokray hides the Windows taskbar on displays it manages. A helper monitors the main process and restores the system bar on exit. **Start at sign-in** adds a shortcut to the current user's Startup folder.

## Notifications and reminders

Lunokray calendar reminders and timers work locally. Access to other apps' Windows notifications is off by default. If you request access under **Notifications → Sources**, Windows decides whether to allow it. Access may be unavailable to an unpackaged app.

With permission, Lunokray reads notification text and the Windows app identity. It keeps up to 32 Windows entries and 32 local events in memory. External banners show an app name and a generic message. The info button reveals the message. A click can open the matching app. Lunokray never runs commands from message text. A single explicit HTTPS link in a message can be opened in your browser by clicking its domain in the detail view. Disconnecting Windows removes the local copies. Clearing the list preserves Windows notification history, calendar tasks and timers.

**Only Lunokray banners** is optional. While the notification listener is active, the guard temporarily sets `ShowBanner` for eligible existing Windows app senders in the current user's notification settings. The protected `banner-recovery-v1.dat` file contains app IDs and prior banner settings for crash recovery. It contains no notification text. The guard releases the settings on pause, disconnect, disable or exit, and respects subsequent changes made in Windows. The recovery file is removed after restoration. A small lock file prevents two guards from updating the settings at once.

Workspace muting suppresses Lunokray notification banners and reminder sounds while keeping the list available. It leaves Windows notification settings unchanged.

## Media, devices and network requests

Windows media sessions supply playback metadata. Browser integration can use controls that the browser exposes through Windows accessibility APIs, visible episode labels and video frames for previews. **Area** mirrors the selected region in a floating window. Check the selection before sharing your screen. Browser integration requires no extension.

The level meter uses readings from the selected output device. It reflects all audio on that output. It does not record audio or require the microphone. Local video, wallpapers and timed lyrics are read from files you select.

**Search LRCLIB** sends the current song title and artist to [LRCLIB](https://lrclib.net/) when you select that command. Opening a local `.lrc` file avoids the lookup. Windows and the relevant applications handle requests to open web pages, widgets, system settings and external apps.

## Remove Lunokray

1. Open **Look and behavior** with **Ctrl + Alt + ,** and turn off **Start at sign-in**.
2. Press **Ctrl + Alt + F12** to quit and restore the Windows taskbar. If the shortcut is unavailable, run `Lunokray.exe --restore` from the program folder.
3. Remove the program files. Back up any notes, workspaces or settings you want to keep before deleting the separate profile directory. Deleting the profile also removes local reminders, pins and copied shortcuts.
