<p align="center">
  <img src="docs/media/cover.png" width="100%" alt="Lunokray on a winter desktop, with the Dock, music, sound and clock in their own sections">
</p>

<p align="center">
  <a href="https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-x64.zip"><img src="docs/media/download.png" width="30%" alt="Download Lunokray for Windows 11 x64"></a>
  <a href="https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-demo.mp4"><img src="docs/media/watch.png" width="29%" alt="Watch the 50-second demo"></a>
  <a href="https://boosty.to/z0ddix/donate"><img src="docs/media/support.png" width="37%" alt="Support development on Boosty"></a>
</p>

<p align="center">
  <a href="https://github.com/z0ddix322/Lunokray/releases/tag/v2.12.0">What’s new in 2.12</a> ·
  <a href="#linux-preview">Linux preview</a> ·
  <a href="docs/guide.md">User guide</a> ·
  <a href="docs/windows-11.md">Windows 11 features</a> ·
  <a href="docs/privacy.md">Privacy</a> ·
  <a href="docs/build.md">Build from source</a> ·
  <a href="#license">License</a>
</p>

**Lunokray** is a free Windows 11 taskbar built in Rust, with a separate [Linux preview](#linux-preview). Put the clock at the top and the Dock at the bottom. Drag the keyboard layout next to the clock, group your favorite apps under one icon, or snap everything back into a single bar.

<p align="center">
  <a href="https://github.com/z0ddix322/Lunokray/releases/download/v2.12.0/Lunokray-demo.mp4"><img src="docs/media/rearrange.gif" width="100%" alt="Dragging the input language away from the speaker, snapping it to the clock and grouping two Dock apps"></a>
</p>

<p align="center">
  <strong>50-second walkthrough</strong> ·
  <a href="https://github.com/z0ddix322/Lunokray/releases/download/v2.12.0/Lunokray-demo.mp4">English</a> ·
  <a href="https://github.com/z0ddix322/Lunokray/releases/download/v2.12.0/Lunokray-demo-ru.mp4">Russian</a> ·
  <a href="https://github.com/z0ddix322/Lunokray/releases/download/v2.12.0/Lunokray-demo-zh-CN.mp4">Simplified Chinese</a>
</p>

## Try it on Windows

1. Download the [Windows 11 x64 ZIP](https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-x64.zip), extract it to a folder you want to keep and run **Lunokray.exe** under your regular account.
2. Press **Win** to find an app or [search for a file](#find-a-file-by-name). Open **Look and behavior** with **Ctrl + Alt + ,** and choose **Panel layout**. You can also right-click the input language on the bar.
3. Choose **Bottom**, **Split** or **Top**, then move individual buttons. **Join all** brings every button to the Dock’s edge. Use **Start at sign-in** if you want to keep this setup when Windows starts.

> **Return to Windows** · Press **Ctrl + Alt + F12** to quit and restore the Windows taskbar. **Ctrl + Alt + F10** shows it for 16 seconds. Press the same shortcut again to switch back early.

**Updating?** Quit Lunokray and replace the old program files. Settings, pins, workspaces and reminders stay in `%LOCALAPPDATA%\Lunokray`. The app is unsigned. You can compare your download with the [SHA-256 checksums](https://github.com/z0ddix322/Lunokray/releases/latest/download/SHA256SUMS.txt).

## Arrange your desktop

| Try this | How it works |
| --- | --- |
| Keep two apps together | Hold one Dock icon over another until the ring fills. Click the group to expand it. Right-click to rename it, add apps or switch between inline and grid views. |
| Put the language switch by the clock | Click **EN** or the current language to cycle through layouts. Pull the button away to detach it. Hold it over the clock and release to join them. |
| Keep the Dock within reach | Open **Panel layout** to center Start and Search while the Dock stays on screen. Switch this off to expand Start from the Dock. |
| Choose where alerts appear | In **Notifications**, open the banner settings. Preview six positions, adjust the glow and choose 3, 5 or 8 seconds. |
| Tidy up the tray | Press **Win + B**, then **Ctrl + H**. Select the icons to hide and click **Done**. A small clock marks a temporary choice. Outside this mode, right-click an icon to open the app’s own menu when available. |

**Clipboard history is on by default.** Press **Ctrl + Alt + V** to search recent text or select **Pause** to stop collection. Recent copies stay in memory until you quit. Only text you pin is saved, protected by Windows for your account. [What Lunokray stores](docs/privacy.md#clipboard)

[Panel layout and keyboard controls](docs/guide.md#panel-layout-and-shortcuts) · [Glass and colors](#make-the-bar-yours) · [Multiple monitors](#work-across-displays) · [Player wave and video](#music-video-and-notifications)

## Find a file by name

Press **Win**, type `Luna`, `budget march` or `*.pdf`, then choose **Files**. Each result shows its parent folder so you can tell two copies of the same file apart.

<p align="center"><img src="docs/media/file-search.png" width="736" alt="Two files named Luna.pdf appear under different folder paths, with buttons to open the file or reveal it in Explorer"></p>

Use the arrow keys to select a result. **Enter** opens it. **Ctrl + Enter** or a right-click reveals it in File Explorer. **F5** refreshes the list.

Search runs in the background across your folders and accessible fixed local drives. It reads names and file attributes, skips system and temporary folders, and stops when you close search. [See the full list of exclusions](docs/guide.md#find-files-and-folders).

## Keep track of every window

<img src="docs/media/windows.png" width="100%" alt="Three live window thumbnails with individual minimize, maximize and close controls">

Click an active app to minimize its window. Click again to bring it back. Hover over a group to see its windows, then hold the pointer over a thumbnail for a full-size preview. Right-click a thumbnail for actions on just that window.

| Pin apps where you want them | Save a layout for each activity |
| --- | --- |
| <img src="docs/media/pinning.png" alt="Dragging an app from the launcher to the pin strip"> | <img src="docs/media/spaces.png" alt="A workspace with a list of apps and a notification toggle"> |
| Drop an app or shortcut on the Dock. Press **Win** while dragging to reveal the pin strip. Drag to reorder, or hold **Ctrl** as you drop to swap two icons. | Make up to nine workspaces. Choose apps, arrange their windows and save their positions. **Win + Alt + 1–9** launches a configured set. You can mute Lunokray reminders for that set. |

Unassigned workspace numbers keep their app menus. Lunokray also imports supported pins from Explorer. The [Windows 11 comparison](docs/windows-11.md) covers shortcuts, grouping, app-specific menus and where Windows still takes over.

## Make the bar yours

<img src="docs/media/settings.png" width="100%" alt="The style gallery, Quick settings with vertical sliders, and the media player">

To get the blue and purple tiles shown above, open **Look and behavior → Panel styles → Settings** and choose **Arctic**. Click the preview to open Quick settings. Choose a different style for each panel or use **Apply to all**. [Follow the illustrated guide](docs/guide.md#styles-and-pointers).

| Control | What you can change |
| --- | --- |
| [Color and transparency](docs/guide.md#color-and-transparency) | Pick a color or paste a hex code for the whole bar or just one section. Glass keeps your custom tint and transparency when you open a menu. |
| [Size and spacing](docs/guide.md#size-and-spacing) | Adjust the bar, app icons, menus, gaps and bottom margin independently. Right-click a Dock divider to open the controls. |
| Animations | Choose Dynamic, Gentle or Spring, or switch motion off. |
| Compact islands | Network, sound and the active keyboard layout start together. Separate them or move the language next to the clock. Battery status appears on laptops and tablets. |
| [Glass and wallpaper](docs/guide.md#glass-and-live-wallpaper) | Choose an aurora or a snowy cabin, use a local photo or video, or add falling snow to your own background. |

[Watch the 11-second color walkthrough](https://github.com/z0ddix322/Lunokray/releases/download/v2.12.0/Lunokray-colors-en.mp4) to see how to tint the whole bar and give the tray its own color.

## Work across displays

By default, maximized windows leave room for the bar at each edge you use. Resize the bar and the work area follows. **Overlay windows** lets maximized windows extend behind it. Each monitor keeps its own scale.

A full-screen game or video hides the bar on that display, including games running in a borderless window that fills the screen. Your other displays stay available. [Choose which displays use Lunokray and when the bar hides](docs/guide.md#multiple-displays-games-and-full-screen-video).

## Dock and effects

Open **Look and behavior → Dock**. Choose which windows each display shows, switch nearby icon magnification on or off, or try the liquid border around the player. Drop files onto the shelf button to collect shortcuts to them across folders. Drag a selection from the shelf to make a copy. Highlight a local file or folder in Explorer and press **Space** for a preview. Depending on the file type, you may see a Windows thumbnail or file details.

## Music, video and notifications

- **Liquid player border** uses the bass, midrange and treble of the Windows output mix. It fades away on pause. Open **Look and behavior → Player wave** for six palettes, a custom five-color gradient, a solid color and a strength slider. [How audio is processed](docs/privacy.md#media-devices-and-network-requests)
- **Playback** follows Windows media sessions. Control tracks, seek, view lyrics or open a local video in Picture in Picture. Hover over the player to reveal Picture in Picture in place of the meter when a video is detected. Browser video and episode controls depend on what the browser and site expose. [Video guide](docs/guide.md#browser-video-and-picture-in-picture)
- **Notifications → Sources** lets you opt into **Only Lunokray banners** for supported apps after granting notification access. Windows handles other sources and system alerts. Click a banner to open the app when Windows makes it available. [Notification behavior and limits](docs/guide.md#calendar-reminders-and-notifications)

## Desktop menus and pointers

<p align="center">
  <img src="docs/media/context.gif" width="100%" alt="The desktop context menu opening View and New submenus, followed by a file menu with Cut, Copy and Rename">
</p>

Enable **Desktop and file menus** under **Language and interface** to use Lunokray for files, shortcuts, folders and blank space on the desktop and in File Explorer. These menus follow the Dock’s color, transparency and Glass settings. Large selections and clicks with **Ctrl**, **Shift**, **Alt** or **Win** use the same menu. For shell extensions, choose **Windows menu** or press **Shift + F10**.

<img src="docs/media/pointers.png" width="100%" alt="Seventeen original Lunokray pointers, including text, link, busy and resize shapes">

In **Look and behavior → Pointers**, preview four palettes and choose a size from 75% to 200%. **All Windows** applies 13 shared pointer shapes after confirmation. The bar, menus and player include 17 shapes. Turn off the option or quit to restore your previous scheme.

[See window previews, pinning and Quick settings in motion](docs/media/demo.gif)

## Useful shortcuts

| Keys | Action |
| --- | --- |
| **Win** or **Ctrl + Alt + Space** | Open the launcher |
| **Win + T** / **Win + B** | Navigate the Dock / open the tray |
| **Win + 1–9, 0** | Switch to an app by position |
| **Alt + Shift + Left / Right** | Move the focused Dock or tray icon |
| **Shift + F10** | Open the selected item’s menu |
| **Ctrl + Alt + ,** | Open Look and behavior |
| **Ctrl + Alt + V** | Search and pin clipboard text |
| **Ctrl + Alt + F12** | Quit and restore the Windows taskbar |

## Linux preview

[**Download 0.1.0 for Linux x86-64**](https://github.com/z0ddix322/Lunokray/releases/tag/linux-v0.1.0) · [Installation and desktop compatibility](linux/README.md)

<p align="center">
  <a href="linux/README.md"><img src="docs/media/linux.png" width="100%" alt="Lunokray on GNOME Shell with an open media player, pinned apps, system controls and the clock on a purple desktop"></a>
</p>

The first Linux preview brings the Dock, local file search, window groups, media controls, app sets and per-display sizing to Linux. The screenshot shows the GNOME extension with a sample player.

| Desktop | Choose this download |
| --- | --- |
| GNOME Shell 45–50 | GNOME extension ZIP |
| KDE Plasma 6, Xfce and other X11 desktops, Sway | Debian or Ubuntu package, or the portable tarball with its dependencies |

Window controls depend on your compositor. The preview keeps your current desktop panels in place. [See which features are available on each desktop](linux/README.md#choose-your-desktop).

## License

Lunokray is source-available under the [Apache License 2.0 with the Commons Clause v1.0](LICENSE). You can use it for free at home or at work, modify it and share it under these terms. Keep the license, the Commons Clause and applicable notices with your copies, and mark any files you change.

**Selling Lunokray requires [separate permission from the author](https://github.com/z0ddix322/Lunokray/issues/new?title=Commercial%20license%20request).** This also applies to paid products or services whose value comes entirely or substantially from Lunokray’s functionality. See the [Commons Clause FAQ](https://commonsclause.com/) for examples. [Third-party components](THIRD-PARTY-NOTICES.txt) retain their own licenses.

## Support Lunokray

Lunokray is free to download. If it makes your desktop easier to use, you can [support development with a one-time donation on Boosty](https://boosty.to/z0ddix/donate). You choose the amount.

[Follow @z0ddix on X](https://x.com/z0ddix) · [Author on Boosty](https://boosty.to/z0ddix) · [Report an issue](https://github.com/z0ddix322/Lunokray/issues) · [Third-party notices](THIRD-PARTY-NOTICES.txt)

For a bug report, include your OS version, Linux desktop and session type if applicable, monitor count, display scaling and steps to reproduce the problem. Remove personal information from screenshots before posting.
