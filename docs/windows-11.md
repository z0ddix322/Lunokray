# Windows 11 taskbar behavior in Lunokray 2.9.0

[Project](../README.md) · [User guide](guide.md) · [Build and test](build.md) · [Privacy](privacy.md)

This page compares Lunokray with Microsoft's guides to [customizing the Windows taskbar](https://support.microsoft.com/en-us/windows/experience/personalization/customize-the-taskbar-in-windows), [navigating the taskbar](https://support.microsoft.com/en-us/accessibility/windows/navigate-and-explore-the-windows-taskbar) and [Windows keyboard shortcuts](https://support.microsoft.com/en-us/accessibility/windows/keyboard-shortcuts-in-windows). Available commands depend on your Windows version, hardware and apps.

## Start, apps and pins

| Task | How it works in Lunokray |
| --- | --- |
| Open Start | Press **Win** or click the four-tile button. The Lunokray launcher includes search, a window list and settings. Turn off **Win opens the launcher** to give the key back to Windows. |
| Open the power-user menu | Right-click Start for system tools. Windows handles **Win + X** and can offer a different set of commands. |
| Search | The search button can open local app, window and tool search or Windows Search. Use Windows Search for indexed files and web results. You can also hide the button. |
| Manage virtual desktops | In **Look and behavior → Taskbar**, choose the Windows **Task View** button, the local **All windows** list or no button. **Win + Tab** still belongs to Windows. |
| Open Widgets | Enable the Widgets button to open the Windows board where available. The button has no persistent weather summary. |
| Pin from File Explorer | Lunokray checks Windows pins in the background. It imports ordinary shortcuts and supported Microsoft Store entries. Detection depends on the Explorer version and the pin format. |
| Pin by dragging | Drop a local EXE, LNK, supported Steam game shortcut or Windows Apps folder item on the Dock. Drag items from the launcher, search or **All windows** onto the pin strip. |
| Unpin | Right-click an app and choose **Unpin from taskbar**. Lunokray stores its own changes locally and leaves Windows pins intact. |
| Reorder | Drag along the row. Hold **Ctrl** to swap two icons or press **Esc** to cancel. The launcher and Dock keep separate orders. |
| Drop a document into an app | Hold it over an icon or thumbnail, wait for the window to appear, then drop it inside the window. The destination app must accept that file and the current privilege level. |
| Find overflow apps | The Dock fits up to 12 buttons. When space runs out, the last button opens the overflow list. Right-click a hidden app and choose **Show in Dock** to exchange it with the last visible app. |

## Windows and context menus

| Task | Action or limitation |
| --- | --- |
| Bring back or minimize a window | Click its icon. Clicking the active single-window app minimizes it. Click again to restore it. |
| Choose a window in a group | Hover over or click the group. You can change the grouped-click behavior in Taskbar settings. |
| Preview a window at full size | Hold the pointer over its thumbnail for about 0.4 seconds. Move away to dismiss the preview without changing focus. Windows can hide the image of a protected window. |
| Minimize, maximize, restore or close | Use the controls on a thumbnail or right-click it for that window's menu. Middle-clicking a thumbnail closes the window. |
| Request another window | Shift-click or middle-click an app icon. A single-instance app may reopen its existing window. |
| Manage a group | **Shift + right-click** opens window or group commands. An ordinary right-click also offers launch and pin actions and, where available, recent files. |
| Run as administrator | Supported apps offer an elevated launch through the normal Windows confirmation prompt. |
| Open recent documents | **Recent files** requests the app's Windows list on demand. Some third-party Jump Lists include pinned documents or custom commands that Lunokray cannot reproduce. |
| Show separate buttons | **Combine windows** offers **Always**, **When full** and **Never**. Separate buttons belonging to the same app move together when you reorder them. |
| Notice app activity | Windows attention requests can highlight icons. Some mail and chat apps expose unread counts in their titles. Arbitrary overlay icons, thumbnail controls and progress bars from third-party apps are outside this support. |
| Right-click empty space | Right-click a divider or unused space inside the bar to reach Task Manager, Windows taskbar settings, Lunokray settings, **Panel styles** and **Size and spacing**. Gaps between sections pass through to the desktop. |
| Right-click the desktop | Turn on **Desktop context menu** in **Language and interface** for the background and supported desktop items. Hold **Shift** before pressing the right button for Windows menus and right-button drags. Unsupported selections and File Explorer windows keep the Windows menu. |

## System tray, shortcuts and displays

| Task | Action or limitation |
| --- | --- |
| Notifications and Quick settings | Choose Lunokray or Windows for the corresponding buttons. **Win + N** and **Win + A** still open the Windows panels. Reading other apps' notifications in Lunokray requires permission. |
| Find moved controls | **Compact islands** is on by default. Open Lunokray Quick settings for hidden tray icons, the keyboard layout, Workspaces, Today and notifications in its bottom row. |
| Open the tray | Use the upward arrow where visible, the Quick settings shortcut or **Win + B**. Click for the app's default action or right-click for its menu. You can reorder icons. Explorer determines which icons and images are available. |
| Double-click a tray icon | Some apps receive two single clicks. If an app requires a double-click, temporarily show the native taskbar with **Ctrl + Alt + F10**. |
| Change audio devices | Click the speaker to choose a playback device or microphone. Right-click for mixer commands. Scroll over an app icon to adjust its active audio session. |
| Manage Wi-Fi, Bluetooth, power and brightness | Direct controls depend on hardware, drivers and current connectivity. Other commands open Windows Settings. |
| Adjust the clock or open the calendar | Right-click the clock for seconds, date and time visibility and Windows settings. Lunokray supplies a local calendar and reminders. |
| Change the keyboard layout | Use the layout button. Its context menu opens Windows language settings. The bar's display language is a separate choice. |
| Show desktop | Click the narrow lower-right edge of a managed monitor. You can turn the button off under **Taskbar**. **Win + D** remains a Windows shortcut. |
| Change position or size | Align the bar to the left or center along the bottom edge. Compact sizing, colors, glass and auto-hide are separate options. |
| Play full-screen video or games | A borderless window covering the full display also qualifies. A standard maximized window that only fills the work area leaves the bar visible. |
| Use multiple monitors | Show the bar on all managed displays or just the main one. Each display has its own DPI, layout and full-screen detection. All bars share the same app list and order. |
| Open touch and accessibility tools | **System tools** links to keyboard, accessibility, focus, device and app-permission settings. The tablet touchpad, pen menu and Windows recording or casting indicators are not fully replicated. |

## Workspace shortcuts and recovery

**Workspaces** saves up to nine app sets. It can start missing apps, position matching ordinary windows and silence Lunokray notifications. Windows virtual desktops remain separate. Apps decide which documents or tabs to reopen.

While **Win opens the launcher** and the workspace shortcut switch are enabled, **Win + Alt + 1–9** starts a configured set. Unassigned slots and **Win + Alt + 0** keep their app-menu behavior. Turn off the switch on the Workspaces page to use all ten app menus from the keyboard. Click **Launch** to run a workspace at any time.

See the [user guide](guide.md) for all shortcuts. Another program can claim a shortcut. Windows handles security prompts.

**Ctrl + Alt + F10** shows the Windows taskbar for 16 seconds. **Ctrl + Alt + F12** quits Lunokray and restores the system bar. If the shortcut is unavailable, run `Lunokray.exe --restore` from the program folder.
