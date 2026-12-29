<p align="center">
  <img src="docs/media/cover.png" width="100%" alt="Lunokray, a Windows 11 taskbar with separate sections for apps, media, system controls and the clock">
</p>

<p align="center">
  <a href="https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-x64.zip"><img src="docs/media/download.png" width="30%" alt="Download Lunokray for Windows 11 x64"></a>
  <a href="https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-demo.mp4"><img src="docs/media/watch.png" width="29%" alt="Watch the full demo as an MP4"></a>
  <a href="https://boosty.to/z0ddix/donate"><img src="docs/media/support.png" width="37%" alt="Support development on Boosty"></a>
</p>

<p align="center">
  <a href="https://github.com/z0ddix322/Lunokray/releases/tag/v2.9.0">Version 2.9.0</a> ·
  <a href="docs/guide.md">User guide</a> ·
  <a href="docs/windows-11.md">Windows 11 features</a> ·
  <a href="docs/privacy.md">Privacy</a> ·
  <a href="docs/build.md">Build from source</a>
</p>

**Lunokray** is a free taskbar for Windows 11, written in Rust. Keep your apps, music, sound output and calendar in one row. Drag the sections into your preferred order, give each menu its own style and use the same controls on every display.

<p align="center">
  <a href="https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-demo.mp4"><img src="docs/media/demo.gif" width="100%" alt="Lunokray in motion, from rearranging apps and previewing windows to changing the Quick settings layout"></a>
</p>

The [full video](https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-demo.mp4) also shows the desktop menu, workspaces, the calendar and the player. These examples use Lunokray’s renderer with sample apps and media.

## Try it on your desktop

1. Download the [Windows 11 x64 ZIP](https://github.com/z0ddix322/Lunokray/releases/latest/download/Lunokray-x64.zip), extract it to a permanent folder and run **Lunokray.exe** as your regular Windows user.
2. Press **Win** for the launcher or **Ctrl + Alt + ,** for **Look and behavior**. The app follows the Windows display language. Choose English, Russian or Simplified Chinese under **Language and interface**. Other system languages default to English.
3. Click the network icon for Quick settings. Try the speaker or headphones to change audio output. Turn on **Start at sign-in** when you are ready.

**Press Ctrl + Alt + F12 to quit and restore the Windows taskbar.** For a quick look at the original taskbar, press **Ctrl + Alt + F10**. It returns to Lunokray after 16 seconds or when you repeat the shortcut.

The executable is unsigned. [SHA-256 checksums](https://github.com/z0ddix322/Lunokray/releases/latest/download/SHA256SUMS.txt) accompany the release. To upgrade, quit Lunokray and replace the program files. Your settings, pins, workspaces and reminders live separately in `%LOCALAPPDATA%\Lunokray`.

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

**To get the blue and purple tiles above**, press **Ctrl + Alt + ,** and click **Panel styles** just above the color swatches. Choose **Settings**, then the third dot, **Arctic**. Click the preview to open Quick settings. [See the three steps in pictures](docs/guide.md#styles-and-pointers).

- **Panel styles** offers seven designs. Choose a panel at the top and browse with the arrows or wheel. Each panel keeps its own choice. **Apply to all** gives every panel the same style.
- **[Size and spacing](docs/guide.md#size-and-spacing)** lets you resize the bar, app icons and menus separately. Adjust the gaps and bottom margin while watching the bar. Right-click a divider inside the bar to jump straight to either appearance page.
- **Compact islands** puts network, volume, audio output and power together. Battery information depends on the device. Open Quick settings for the tray, keyboard layout, workspaces and notifications.
- **Glass and wallpaper** includes an aurora, a snowy cabin and support for local pictures and videos. Add snowfall to your own background or pause it.
- **Games and video** can cover the bar on their display, including borderless windows that fill the monitor. Other displays keep their own bar. Auto-hide at the bottom edge is optional.
- **Media** follows Windows playback sessions. Use the player for local files, seek controls, lyrics and Picture in Picture. Browser PiP and episode navigation depend on the controls the browser and site expose. See the [video guide](docs/guide.md#browser-video-and-picture-in-picture).

## A desktop menu and 17 pointers

<p align="center">
  <img src="docs/media/context.gif" width="100%" alt="The desktop context menu opening View and New submenus, followed by a file menu with Cut, Copy and Rename">
</p>

Enable **Desktop context menu** in **Language and interface** for the desktop background and supported desktop items. Hold **Shift** before you right-click or start a right-button drag to use Windows. File Explorer windows and unsupported selections keep their Windows menus.

<img src="docs/media/pointers.png" width="100%" alt="Seventeen original Lunokray pointers, including text, link, busy and resize shapes">

Hover over the pointer samples in settings to try them inside Lunokray. Applying the supported shapes across Windows is a separate option that asks for confirmation. Turn it off or quit to restore your previous pointers.

## Useful shortcuts

| Keys | Action |
| --- | --- |
| **Win** or **Ctrl + Alt + Space** | Open the launcher |
| **Win + T** / **Win + B** | Navigate the Dock / open the tray |
| **Win + 1–9, 0** | Switch to an app by position |
| **Alt + Shift + Left / Right** | Move the focused Dock or tray icon |
| **Shift + F10** | Open the selected item’s menu |
| **Ctrl + Alt + ,** | Open Look and behavior |
| **Ctrl + Alt + F12** | Quit and restore the Windows taskbar |

## Support Lunokray

If you use Lunokray, you can [make a one-time donation on Boosty](https://boosty.to/z0ddix/donate). You choose the amount. The app is free to download.

[Author on Boosty](https://boosty.to/z0ddix) · [Report an issue](https://github.com/z0ddix322/Lunokray/issues) · [Third-party notices](THIRD-PARTY-NOTICES.txt)

For a bug report, include your Windows version, monitor count, display scaling and steps to reproduce the problem. Remove personal information from screenshots before posting.
