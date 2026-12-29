# How Lunokray 2.9.0 uses your data

[Project](../README.md) · [User guide](guide.md) · [Windows 11 behavior](windows-11.md)

Lunokray runs under your Windows account. You can use the bar without creating an account or signing in to an online service.

## Local files

The profile lives in `%LOCALAPPDATA%\Lunokray`. You can paste that path into File Explorer.

| File or directory | What it holds |
| --- | --- |
| `preferences.json` | Display language, panel styles, sizes and spacing, panel behavior, pointer and desktop menu options, notification preferences, and paths to selected wallpaper files |
| `app-pins.json`, `Shortcuts\` | Pinned apps, app identifiers and copies of supported shortcuts. A shortcut can contain launch arguments. |
| `icon-order.json`, `tray-order.json` | Ordering for app and tray icons |
| `workspaces.json` | Workspace names, shortcut and mute settings, executable paths or Windows app IDs, and saved window positions, states, display names, work areas and DPI |
| `planner.json`, `planner.json.bak` | Notes, tasks, reminders, timer settings and a local backup |
| `health.json` | Local diagnostics about the version, bar processes, displays, module status and rendering |
| `startup-error.txt` | An error report if startup fails |

File paths can include your Windows user name and folder names. Keep the profile private. Before reporting a bug, remove personal details from any screenshots or excerpts you share. Paths to apps, media and wallpapers can change when you move to another PC.

## Windows integration

- **Launcher and Dock.** Lunokray reads installed apps, supported File Explorer pins, icons and open windows. Window titles support search, previews and unread counts for some apps. Choosing **Recent files** asks Windows for the selected app's recent documents. Changes to Lunokray pins stay in the local profile.
- **Workspaces.** You decide which apps to add and when to record a layout. A layout snapshot records geometry for ordinary windows. It excludes document names, browser URLs, window captions and command-line arguments. Temporary window and process identifiers help match windows during the session. A workspace can start the selected programs and reposition matching windows. Those programs control their own session recovery.
- **Keyboard and mouse.** **Win opens the launcher** enables handling of the Win key and supported taskbar shortcuts. Lunokray does not keep a keystroke history. The optional **Desktop context menu** checks the desktop view and its selection when you right-click there. Hold **Shift** before pressing the right button to use the Windows menu or right-button drag. File Explorer windows keep their own menus.
- **Pointers.** By default Lunokray draws its own pointers inside the app. **Use across Windows** requires a separate confirmation. The Windows-wide change lasts while Lunokray runs. Exiting restores the previous pointer scheme.
- **Taskbar and sign-in.** Lunokray hides the Windows taskbar on displays it manages. A helper monitors the main process and restores the system bar on exit. **Start at sign-in** adds a shortcut to the current user's Startup folder.

## Notifications and reminders

Lunokray calendar reminders and timers work locally. Access to other apps' Windows notifications is off by default. If you request access under **Notifications → Sources**, Windows decides whether to allow it. Access may be unavailable to an unpackaged app.

With permission, Lunokray can read text from notifications across apps. The list holds up to 32 entries in memory. An external notification banner shows the app name and a generic message. Opening the entry can reveal the notification text. Disconnecting Windows removes the local copies. Clearing the list leaves Windows notification history, calendar tasks and timers intact.

Workspace muting suppresses Lunokray notification banners and reminder sounds while keeping the list available. It leaves Windows notification settings unchanged.

## Media, devices and network requests

Windows media sessions supply playback metadata. Browser integration can use controls that the browser exposes through Windows accessibility APIs, visible episode labels and video frames for previews. **Area** mirrors the selected region in a floating window. Check the selection before sharing your screen. Browser integration requires no extension.

The level meter uses readings from the selected output device. It reflects all audio on that output. It does not record audio or require the microphone. Local video, wallpapers and timed lyrics are read from files you select.

**Search LRCLIB** sends the current song title and artist to [LRCLIB](https://lrclib.net/) when you select that command. Opening a local `.lrc` file avoids the lookup. Windows and the relevant applications handle requests to open web pages, widgets, system settings and external apps.

## Remove Lunokray

1. Open **Look and behavior** with **Ctrl + Alt + ,** and turn off **Start at sign-in**.
2. Press **Ctrl + Alt + F12** to quit and restore the Windows taskbar. If the shortcut is unavailable, run `Lunokray.exe --restore` from the program folder.
3. Remove the program files. Back up any notes, workspaces or settings you want to keep before deleting the separate profile directory. Deleting the profile also removes local reminders, pins and copied shortcuts.
