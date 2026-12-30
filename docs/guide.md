# Lunokray 2.12.0 user guide

Lunokray gives you a Dock, an app launcher, Quick settings, media controls, a calendar and optional live wallpaper on Windows 11.

## Start here

1. Extract the ZIP to a folder you want to keep. If you downloaded just the executable, put it in a permanent folder. Run **Lunokray.exe** under your regular Windows account.
2. Press **Win** to open the launcher. Press **Ctrl + Alt + ,** to open **Look and behavior**. The gear in the launcher opens the same settings.
3. Choose **Language and interface → Display language**. Pick **English**, **Русский**, **简体中文** or **Follow Windows**. The interface language is independent of your keyboard layout. Your notes and personal labels keep their original text.
4. Try the bar on each display. When you're ready, turn on **Start at sign-in** in **Look and behavior**.

**To restore the Windows taskbar now, press Ctrl + Alt + F12.** To show it for just 16 seconds, press **Ctrl + Alt + F10**. Press that shortcut again to return early.

If another program has taken the quit shortcut, press **Win + R** and enter the full path to the executable followed by `--restore`. Put only the path in quotes, for example `"C:\Apps\Lunokray\Lunokray.exe" --restore`.

## Panel layout and shortcuts

- Hold one Dock icon over another until the ring fills to create a group. Right-click it to name it, add apps or switch between inline and grid views.
- Open **Look and behavior → Panel layout**. Move individual blocks to either edge, try two rows, or keep Start and Search floating in the center while the Dock stays available.
- Select the bell in Notifications for banner position, soft glow and display time. Send yourself a sample to see the result.
- New text copies go into a local history by default. Press **Ctrl + Alt + V** to search the list or select **Pause**. Only text you pin survives a restart.
- Press **Win + B** to open the tray. Right-click for the app's own menu when available. Press **Ctrl + H**, click icons to change their visibility and choose **Done**.

**Keyboard layout.** The current input language starts next to the speaker. Click the language to switch layouts in the active app. Right-click the input language for keyboard settings or a shortcut to **Panel layout**. In **Panel layout**, select **By sound**, **By clock** or **Separate**. The language of the Lunokray interface is a separate preference.

**Joining and separating.** Move a button left or right to reorder it. Pull it away from its row and release to detach it. Hold it over a neighbour for about 0.4 seconds until the outline fills, then release. For the Dock, drag the Start button or the space between buttons. Dragging an app icon manages apps instead. Select the chain next to a row to connect it to the previous button or break that connection. **Join all** brings all blocks to the Dock's edge. **Separate all** preserves their order. The reset arrow restores the default layout.

In **Panel layout**, drag an entire block to the opposite edge or choose the arrow next to its name. Press **Esc** during a drag to cancel. All blocks start at the bottom. Choosing the two-row preset puts Quick settings and the clock at the top. Switch off centering to expand the Dock into the launcher again. For keyboard control, press **Win + T**, use **Tab** or **Shift + Tab** to move between blocks, then **Alt + Shift + Left** or **Right** to move the focused item.

**Dock groups.** Release quickly to reorder. Holding for about half a second groups compatible apps. Middle-click a group to open its grid at any time. A group that cannot fit inline switches to the grid. Dissolving a group restores its separate icons. Separate windows of the same app still follow the window grouping rule.

**Clipboard.** Search with **Ctrl + F**. Use **Ctrl + P** to pin or unpin, **Enter** to copy, then **Ctrl + V** in the destination. Select **Pause** before copying sensitive information. This choice survives a restart. [Read about retention](privacy.md#clipboard).

**Tray.** In management mode, select the icons to hide and click **Done**. Select them again to bring them back. In this mode, **Ctrl + Shift + H** restores all icons, including those of closed apps. A small clock marks a temporary choice. If Windows replaces that icon or cannot confirm its identity, it becomes visible again. Permanent choices use unique Windows identifiers.

## Find the controls

**Compact islands** is on by default. Click the network icon to open Lunokray Quick settings. The bottom row contains **System tray icons**, the keyboard layout, **Workspaces**, **Today and shortcuts** and **Notifications**. Turn off **Compact islands** under **Language and interface** for the wider arrangement.

In **Look and behavior → Taskbar**, choose left or center alignment, window grouping, the displays that should carry the bar and which buttons to show. Search, Task View, Widgets and app activity indicators have their own options. Quick settings and notifications can open the corresponding Windows panels. **System tools** links to accessibility, input, device and app-permission settings.

- Right-click the clock to show seconds or hide the date and time. Right-click the calendar icon to bring them back.
- Click the narrow lower-right edge to show the desktop. With every block at the top, use the upper-right edge. Click again to restore the windows. You can turn off that button under **Taskbar**.
- Press **Esc** to leave a menu. When a Lunokray menu has focus, **Alt + F4** closes the menu and leaves the bar running.

## Find files and folders

Press **Win** or use the local search button. Type at least two characters, or one Chinese character. Try `budget march`, `*.pdf` or `notes .txt`. The words can be in any order. If the keyboard layout is wrong, search also checks the corresponding English or Russian keystrokes.

- Choose **Files** to hide apps, tools and open windows. **All** brings those results back.
- Use the arrow keys to select a result. **Enter** opens it. **Ctrl + Enter**, a right-click or **Open file location** selects the item in File Explorer. The second line of each match shows its parent folder.
- **F5** refreshes the results. **Esc** clears the query. A second press closes the menu.

Lunokray searches the current user’s folders and accessible fixed local drives in the background. Results arrive as the search proceeds. The best 60 file and folder matches are shown. Search skips system and temporary folders, other user profiles, hidden items, caches, links to other directories, network storage and files that would need a cloud download. It reads names and file attributes. Closing search cancels the scan and clears its short-lived directory cache.

## Pin and arrange apps

**From File Explorer or the desktop.** Drag one or more apps to the Dock. A vertical marker shows where they will go. Release to pin them. The original items stay in place. Local EXE files, LNK shortcuts, Windows Apps folder items and supported Steam game shortcuts with numeric IDs are accepted.

**From the launcher.** Press **Win** and drag a tile to the **Pin to taskbar** strip at the bottom. You can also drag from search or **All windows**. While dragging from File Explorer, press **Win** to reveal the pin strip.

**From a context menu.** Right-click an app in Lunokray to pin or unpin it locally. You can also select **Pin to taskbar** in Explorer where available. Lunokray imports supported changes when Windows refreshes its pin list. If you unpin an app inside Lunokray, a routine refresh will leave it unpinned. To import the same app again from Explorer, unpin it in Windows, wait for the refresh, then pin it again.

| To do this | Use this action |
| --- | --- |
| Move a Dock icon | Drag it left or right, or use **Move left** or **Move right** in its menu. Hold **Ctrl** as you drop it to exchange two icons. |
| Swap launcher tiles | Clear the search field and drag one tile onto another. Scroll while dragging to change pages. |
| Cancel a move | Press **Esc** or release outside the row or grid. |
| Move a whole section | Drag its divider. |
| Show a hidden app | Open **More apps**, right-click the app and choose **Show in Dock**. It exchanges places with the last visible app. |
| Pass a file to an app | Hold the file over the icon or thumbnail, wait for the window to appear, then drop inside that window. The app must support that file and drop operation. |

The launcher and Dock save their orders separately and share them across monitors. Reordering an app preserves its pin status. An unpinned app disappears when its last window closes.

## Work with windows

Click an active app's icon to minimize its window. Click again to restore it. With several windows open, the group normally shows thumbnails. To see separate labeled buttons, choose **Taskbar → Combine windows → Never**. **When full** keeps windows separate until space runs out.

Hover over a running app to see one thumbnail per window. Duplicate titles are numbered. Hold the pointer over a thumbnail for about 0.4 seconds to preview the window at full size. Move away to cancel or click to switch. Use the controls above the thumbnail to minimize, maximize, restore or close that window. A middle-click on the thumbnail closes it. Windows may withhold an image for protected content.

### Right-click actions

- **Start** opens Windows tools. Right-click the divider inside the Dock for Task Manager, Windows taskbar settings, Lunokray settings, **Panel styles**, **Color and transparency** and **Size and spacing**. The space between two islands belongs to the desktop.
- **An app icon** offers pinning, window and launch actions. Depending on the app, you can open its location, inspect properties or request administrator privileges through Windows. Shift-click or middle-click an icon to request another window.
- **Shift + right-click** opens commands for a window or group. Right-click an individual thumbnail to address only that window.
- **Recent files** asks Windows for documents associated with the selected app. Some apps maintain separate lists that Windows does not expose.
- **The speaker, network, clock, layout, power, notifications and Bluetooth** each have context-specific controls. Right-clicking an icon inside the tray opens that app's own menu.
- Turn on **Desktop and file menus** in **Language and interface** to open Lunokray on the desktop and in File Explorer. Right-click a file, shortcut, folder or blank space in the file list. Right-clicking an item in an existing selection keeps the group selected. **New** and **Paste** on blank space target the current folder. If you switch tabs or change the selection, the original command is cancelled.
- Right-click with **Ctrl**, **Shift**, **Alt** or **Win** held. Large selections keep the same menu. The panel verifies all selected items before running an action, even when two selections have the same size.
- When another mouse button is down, release the buttons to see the menu. For a left-button drag within the same desktop or folder view, right-click to cancel the drag. The menu is available only if the original selection and location can still be verified.
- Release modifiers before confirming deletion. **Open** is disabled for groups larger than 15 to prevent hundreds of windows from opening at once.
- Choose **Windows menu** or press **Shift + F10** to reach shell extensions. Windows still handles unsupported views, virtual items and uncertain targets.

## Set up a workspace

A workspace is a named group of apps with optional window positions and a quiet setting. You can create nine sets. For example, put your editor and browser side by side for work, then make a second set for a game or an evening video.

1. Open **Workspaces** from Quick settings or Today. Choose a numbered slot. Click its name to rename it and press **Enter** to save. Leave the field blank to restore its original name.
2. Select **Customize** or **Apps**. Search pinned and open apps, check the ones you want and select **Done**. If an app is missing, open it or pin it first and reopen the picker.
3. Arrange the selected windows and choose **Save positions**. This updates the positions of selected apps that are open. Click a saved window count to forget an app's positions. The **×** removes the app from this set.
4. Alternatively, choose **Capture all windows**, review the counts and confirm **Save layout**. This replaces the selected set's app list and positions with the current ordinary windows. A set supports up to 48 apps and 128 saved windows.
5. Turn on **Mute Lunokray notifications** if you want to suppress Lunokray banners and reminder sounds while the workspace is active. The notification list stays available. Windows keeps its own notification settings.
6. Click **Launch** or press **Win + Alt + 1–9** for the matching slot. Choose **Turn off workspace** to stop using this set and resume normal notifications. Its windows stay open.

Lunokray reuses matching windows, starts missing apps and adjusts saved positions to the available displays and DPI. If a display is disconnected, its windows fall back to the main display. Tool windows, dialogs and always-on-top windows can be skipped. A workspace saves app identities and window geometry. Each app controls which tabs, files or additional windows it restores. Launching another set leaves unrelated apps open.

With **Win opens the launcher** enabled, the workspace shortcut switch is on by default. A configured slot takes precedence over that app's usual **Win + Alt + number** menu. Unassigned slots keep the menu. Turn off the shortcut switch on the Workspaces page to restore all app menus and continue launching sets by clicking.

## Keyboard shortcuts

The Win-key actions below apply when **Win opens the launcher** is on. Open **Look and behavior → Shortcuts** to see additional commands.

| Keys | Action |
| --- | --- |
| Win | Open the launcher or close the current menu |
| Ctrl + Alt + Space | Open the launcher with an alternative shortcut |
| Win + T | Focus the Dock and advance through icons on repeated presses |
| Win + B | Open the tray grid |
| Win + 1–9 or 0 | Choose the app in position 1 through 10 |
| Win + Shift + number | Request another window |
| Win + Ctrl + number | Switch to the app's last window |
| Win + Alt + number | Launch an assigned workspace or open the corresponding app menu |
| Win + Ctrl + Shift + number | Request an elevated launch where supported |
| Arrows, Home, End | Move focus in the Dock or tray |
| Shift + F10 | Open the selected icon's menu |
| Alt + Shift + Left or Right | Move the focused Dock or tray icon |
| Enter, Esc | Confirm or leave navigation |
| F5, Page Up, Page Down in the tray | Refresh or change pages |
| Ctrl + Alt + , | Open Look and behavior |
| Ctrl + Alt + V | Search, copy and pin clipboard text |
| Ctrl + Alt + F10 | Temporarily show the Windows taskbar |
| Ctrl + Alt + F12 | Quit Lunokray and restore the Windows taskbar |

Windows keeps **Win + E**, **Win + D**, **Win + S**, **Win + Tab**, **Win + A** and **Win + N**.

## Color and transparency

Press **Ctrl + Alt + ,** and choose **Color and transparency** in **Look and behavior**. You can also right-click the divider inside the Dock. The editor floats above the bar so you can keep an eye on the result.

![Choosing a custom bar color and changing transparency](media/colors.png)

1. Choose **All blocks**, **Apps**, **Player**, **Tray** or **Clock**. The four color groups follow their buttons as you move them. Network, sound and the input language share the **Tray** color even when separated.
2. Pick a swatch, enter a six-digit hex color such as `#32206E`, or use the rainbow strip and the color field above it. The field changes saturation from left to right and brightness from bottom to top.
3. Drag **Transparency**. At **0%** the background is solid. At **100%** you see the desktop behind the icons. The buttons still work. You can use the wheel or arrow keys for one-percent steps. **Shift + Arrow** moves ten steps. **Esc** during a drag cancels that gesture.
4. Choose **Done** to close. Changes are saved as you work. **Undo changes** restores all four color groups to their state when you opened the editor. **Use theme** returns the selected blocks to their theme background.

Color and transparency apply to the bar on every display. Changing a color keeps each block’s transparency, and changing transparency keeps its color. Desktop and File Explorer context menus and their submenus use the Dock’s color, transparency, accent and Glass settings. If your blocks have different colors, edit the Dock to change these menus. **Menu scale** also applies to them. **Accent** controls the highlights in the interface. With **Glass** on, a custom color keeps the glass edge.

## Size and spacing

Press **Ctrl + Alt + ,** and choose **Size and spacing** below **Color and transparency**. Right-clicking a divider inside the Dock gives you a shortcut to the same page. The editor stays in place while you change the bar.

![Look and behavior and the six live size controls](media/sizing.png)

Start with **Compact**, **Default** or **Large**, then adjust any of the six sliders. The same settings apply to all displays. Windows scaling and available space determine the final size on each screen.

| Control | What changes |
| --- | --- |
| Bar scale | Resize the row from 75% to 150%. The pixel readout shows the height on this display. |
| Icon size | Resize Dock icons from 18 to 32 units before scaling. |
| Icon spacing | Set the space between icons. The minimum grows for small icons to keep each one easy to click. |
| Section spacing | Move the islands closer together or farther apart. |
| Edge margin | Leave up to 24 units at each occupied edge, or set the gap to zero. |
| Menu scale | Resize popup menus from 80% to 125%. This editor stays at a fixed size. |

Drag a slider, scroll over its row or use the minus and plus buttons. **Tab** or **Up / Down** selects a row. **Left / Right** changes the value, and **Home / End** selects the minimum or maximum. Changes take effect immediately. **Esc** during a drag cancels that drag. **Undo changes** returns all six controls to their values when you opened the editor. **Done** closes it.

With **Overlay windows** off, each managed display reserves space for the actual bar height and margin on each occupied edge. Resizing the bar updates the space available to maximized windows. **Overlay windows** lets a maximized window extend behind the bar. Automatic hiding also releases this space. When the reserved height changes, Lunokray adjusts matching maximized windows without activating them. Restored windows and snapped layouts keep their positions. Apps that manage their own window bounds can ignore the Windows work area.

## Styles and pointers

Press **Ctrl + Alt + ,** to open **Look and behavior**. Click the **Panel styles** label above the color swatches. You can also right-click a divider inside the Dock and choose **Panel styles**.

To reproduce the Quick settings layout in the project screenshots, select **Settings** at the top left, then click the **third dot** under the preview for **Arctic**. Click the preview to open Quick settings. Later you can open it with the network icon. Each screenshot shows a separate panel.

![From Look and behavior to Arctic in three steps, with the controls highlighted](media/gallery.png)

Choose another panel at the top, such as **Player**, and click either neighboring preview to try the next style. The arrows, dots and mouse wheel also let you browse all seven designs. The gallery applies each choice to that panel as you browse. **Apply to all** asks for confirmation before replacing any other custom choices.

With Lunokray running, use `Lunokray.exe --gallery`, `Lunokray.exe --colors` or `Lunokray.exe --sizes` to open a page directly.

Use the small control at the right of the theme row for the detailed editor. Select a whole section or one menu. **Wallpaper backdrop** uses the current wallpaper thumbnail where available. **Inherit** returns a menu to its section's style. In the editor, click **Apply** to keep changes or go back to discard the preview.

Click the mode name under **Animations** to cycle between **Dynamic**, **Gentle** and **Spring**. In **Spring**, menus expand from the bar and settle back into position. A block lifts slightly as you drag it. If the desktop menu is enabled and Windows allows animations, it opens from the click point. The switch turns transitions off. When Windows and the app allow it, minimizing and restoring moves a window toward or away from its icon. Clicking again reverses the motion.

In **Look and behavior → Pointers**, hover over the 17 samples, choose **Lunokray**, **Dark**, **Accent** or **Aqua**, and adjust the size from 75% to 200%. The default white set matches the gallery. The motion switch controls animation inside Lunokray.

Choose **Lunokray** to use the shapes on the bar, in menus and in the player. **All Windows** asks for confirmation before replacing 13 shared pointers for this session. Apps can draw their own pointers. Turn the option off, pause Lunokray or quit to restore the previous system shapes.

The system pointers appear shortly after the bar starts. If Windows briefly cannot read a cursor, Lunokray checks it again without writing to that role. Changing the system scheme suspends the override. Use **Try again** on the Pointers page to apply your chosen style again. You can also run `Lunokray.exe --retry-pointers` while the bar is running. It works only if you previously confirmed **All Windows** and the replacement was interrupted. It leaves an active scheme alone.

## Quick settings, tray and audio

Click the network icon. The controls available in Quick settings depend on the style you chose. With circular controls, the left dial adjusts volume and the right dial adjusts the current display's brightness. Drag along a dial or scroll over it. If the monitor cannot report brightness, **Display** opens Windows Settings. External displays may need DDC/CI enabled.

- Open the network or Bluetooth card to inspect available details such as the network name, band, connected headphones or battery. Turning off Wi-Fi or Bluetooth and locking the PC require confirmation.
- Night light and airplane mode open Windows settings. **Power** also offers brightness and sleep settings.
- Open the tray from Quick settings, the upward arrow where visible or **Win + B**. Click an icon for its default action, right-click for its menu and use the wheel or arrow keys to browse. If a particular app requires a double-click, temporarily show the original Windows taskbar.
- On desktop PCs, the compact status section starts with network, speaker and keyboard layout buttons. Laptops and tablets also show their battery, including while charging. Hover over the speaker to see a connected headset’s charge when available.
- Click the speaker or open **Sound**. Select **Audio output** or **Microphone**, then choose the device. Changing tabs alone leaves your devices unchanged. A check mark identifies the current choice.
- The selected device becomes the default for normal and multimedia use. Windows keeps its separate communications role. Apps with their own routing may continue using another device.
- Scroll over the speaker to change master volume. Middle-click to mute or unmute. Right-click for sound settings and the mixer. Scroll over a running app's icon to change its own volume when it has an audio session.

## Calendar, reminders and notifications

Open the calendar and enter a task with a time, such as **Dentist tomorrow at 15:00**. Check the date and time in the preview, enable the reminder and press **Enter**. Use a future time in 24-hour format.

The calendar understands **today**, **tomorrow** and **the day after tomorrow**, as well as their Russian and Simplified Chinese equivalents. For example, **明天15:00看牙** schedules the same reminder. Date words are interpreted in new timed tasks. When you edit an existing title, those words remain part of the title.

The bell opens your notification history. Click a calendar banner to open its day or a timer banner to open the clock. The **×** dismisses just the banner. A notification from another app can open its matching window or registered app. Use the info button on a banner or row to read the message. A single complete HTTPS link in the text gets a separate button labeled with its domain. Windows may withhold the link to a specific conversation or page.

In **Notifications → Sources**, enable banners and grant Windows notification access if available. The list retains up to 32 entries in memory per source group. Clearing it preserves Windows notification history, tasks and timer data.

Windows displays app banners by default. Confirm **Only Lunokray banners** to temporarily hide Windows pop-ups from eligible apps while the listener is available. The replacement shows the source name and a generic message. New or protected sources, system alerts and apps with unsupported settings keep their Windows behavior. Lunokray skips its own banner when Windows is responsible. This setting applies to an entire app, so different notification types from one sender share a setting. Turn it off, pause Lunokray or quit to release the changes.

## Glass and live wallpaper

Press **Ctrl + Alt + ,** and choose **Glass and wallpaper**.

- **Glass** adds highlights. Choose **Light** or **Dense** for theme backgrounds. Your chosen custom color and transparency apply to the bar and its open panels at every Glass level. Select **Use theme** to return to the theme fill.
- **Live wallpaper** uses one selection across monitors. Choose **Aurora**, **Sunset**, **Sapphire** or **Snow**. Set the animation speed or pause it.
- **Snow** is a winter landscape with a cabin. Turn off **Falling snow** to keep the landscape alone. Other scenes and custom wallpapers share a separate snow switch.
- Choose **Add your own** and select a local image or video. Hold **Ctrl** to select several. The first becomes active and the others appear in **My wallpapers**. Removing a list entry leaves the file on disk. Add a file again after moving or renaming it.
- JPEG, PNG and MP4 with H.264 are useful starting points. Other formats depend on Windows codecs. Videos loop silently. The image fills each screen while keeping its proportions, so the edges can be cropped.
- On a custom wallpaper, the speed control beside **Falling snow** adjusts the flakes while video continues at its original speed. Pausing stops both.

Animation pauses on covered displays and can continue on a free display. Turn off **Live wallpaper** or quit Lunokray to return to the Windows background.

## Multiple displays, games and full-screen video

By default, each managed display has a bar. Pins, media controls, sound and settings are shared. In **Look and behavior → Dock → Windows on taskbars**, choose **All windows**, **This display only** or **Primary and local**. The last option puts every window on the bar on the main display and local windows on each other bar. Icons and layout adapt to the monitor's scale. Move the pointer to the desired display before pressing **Win**. If a menu is already open, click the desired button on the other bar to move there. Lunokray checks the layout when a monitor connects or disconnects. Unmanaged displays keep the Windows taskbar.

**Hide for full-screen apps** is on by default. A game or video covering the entire display hides that bar, including in borderless full-screen mode. Moving the pointer to an occupied edge keeps it hidden. Press **Win** to call the launcher, or leave full screen to restore the bar. Other monitors remain available.

To hide the bar during ordinary desktop use, enable **Auto-hide at the edge**. Point to an edge that holds blocks on that display to bring the bar back. This setting is off by default.

## Dock and effects

Press **Ctrl + Alt + ,** and choose **Dock** at the bottom of **Look and behavior**. The file shelf collects paths to items from different folders. Drop files onto its button or use **Add to shelf** on a local file. Dragging from the shelf copies files. Removing a shelf entry keeps the original. Press **Space** to preview a highlighted file or folder on the desktop or in Explorer, then **Esc** to close the preview. For PDF, office and video files, the preview shows a Windows thumbnail when available or file details.

Open **Look and behavior → Player wave** or choose **Wave colors and strength** inside **Dock**. Pick a palette, then select any of its five colors. Drag the hue strip and color field or enter a six-digit HEX code. **Solid color** uses the selected color for the whole border. The pencil restores your last custom mix. **Reset** returns to Tide at 78% and keeps your mix. Use **--wave** to open this page on a running instance.

**Liquid player border** follows the audio on the default Windows output while media is playing. Bass drives broad swells, midrange shapes the second current, and treble adds fine ripples. Drag **Strength** from 1% to 100% or use the mouse wheel over it. Click the slider, then press an arrow key for a one-point adjustment or hold **Shift** for five points. The sample in these settings continues without music. The actual player fades to rest on pause or silence. Enable both **Animations** and **Media on the bar**. A running instance also accepts **--dock** to open these settings and **--shelf** to toggle the file shelf.

## Music and lyrics

The meter reflects all audio on the current output device. It stops while playback is paused. It does not use the microphone.

Open the player and click the quotation-mark icon. For a music track with a known duration, open a timed **.lrc** file. Lines highlight as the track plays. Click a line to seek where the player supports it.

**Search LRCLIB** sends the current song title and artist to lrclib.net when you choose that command. It is available for supported music apps. Browser videos use separate controls. Changing tracks clears the previous lyrics.

## Local video

Open the player, choose **Open file** and select a video. Hover over the player on the bar. The meter on the right fades into a Picture in Picture button. Click it to float your video and click it again to return to the original window size. In the video window, press **P** for the same action. To start in the floating window, choose **Picture in Picture → Open video file**.

| Keys in the video window | Action |
| --- | --- |
| Space | Pause or resume |
| Left or Right | Seek 5 seconds |
| Ctrl + Left or Right | Seek 15 seconds |
| Page Up or Page Down, Shift + Left or Right | Play the previous or next video in the same folder |
| Up or Down, mouse wheel | Adjust video volume |
| M | Mute or unmute |
| R | Toggle repeat |
| P or Enter | Toggle the mini-player |
| Esc | Expand the mini-player or close the regular video window |

Files are ordered by name with numeric sorting, so episode 10 follows episode 9. Navigation stops at the ends of the list. Playback depends on Windows decoders. For a network or cloud video, save a local copy first.

## Browser video and Picture in Picture

1. Start a video. Lunokray updates the available media sources automatically. Hover over the player. When Lunokray identifies a video, the four meter bars fade into a Picture in Picture (PiP) button. Click it to float the video. For an audio-only session, the video button stays hidden.
2. Click the title to see a preview and playback controls. A visible player can supply a live frame. A background tab may offer only cover art. For multiple sources, open **Choose player**, browse with the arrows or wheel, then click the preview or **Float video**.
3. Click the PiP button again or choose **Back to tab** to end floating playback. The video continues in the browser.

On supported Chrome players, PiP can start and stop with Chrome minimized, without an extension. Chrome must expose a PiP command for the specific video. If multiple players share a title, open the desired tab once to identify it. If you started Lunokray with Chrome already minimized, let the video appear on the bar before minimizing Chrome again.

Hover over the floating video to reveal **Prev. ep.** and **Next ep.** In the expanded player or source card, use the episode buttons, **Left / Right** or **Page Up / Page Down**. Separate controls seek 10 seconds within the current video.

Lunokray looks for Windows media commands and accessible page controls. On AStar pages with numbered episode cards, it can find the adjacent episode even when the list runs in descending order. It stops at the end of the list. If the adjacent episode is missing, the controls are hidden or there are several ambiguous matches, choose the episode on the page.

If the browser offers no PiP command, keep the target tab visible and choose **Area** or **All windows → Select area**. Drag around the video. This mode mirrors the selected region and can pause when the source window changes. Protected video may be blank. Click PiP again or press **×**, **Esc** or **Enter** in the floating region to stop it.

## Quit, restart or remove

Turn off **Start at sign-in** if you want Windows alone at the next login. Press **Ctrl + Alt + F12** to quit. Open **Lunokray.exe** again to return to Lunokray.

Your profile is in `%LOCALAPPDATA%\Lunokray`. It includes preferences, notes, reminders, workspaces, pins and icon order. Back it up before removing it. Deleting the program files leaves the profile separate.
