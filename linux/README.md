# Lunokray for Linux

**0.1.0 · First public preview · x86-64**

A floating taskbar for launching apps, switching windows, finding files and controlling playback. Arrange four separate sections for apps, media, system controls and the clock. Each section can have its own background color and opacity. Change the height and icon size without moving your existing desktop panels.

[Download the Linux preview](https://github.com/z0ddix322/Lunokray/releases/tag/linux-v0.1.0) · [Windows edition](https://github.com/z0ddix322/Lunokray) · [Support development](https://boosty.to/z0ddix/donate)

![The Lunokray player on GNOME Shell with a sample track](https://raw.githubusercontent.com/z0ddix322/Lunokray/linux-v0.1.0/docs/media/linux.png)

## Choose your desktop

| Desktop | Recommended download | Window support |
| --- | --- | --- |
| GNOME Shell 45–50 | GNOME extension ZIP | Live previews, grouping and window controls through GNOME Shell |
| KDE Plasma 6 on Wayland | Debian package or tarball | KWin provides a window list, activation, minimize, maximize and close |
| Xfce, Cinnamon, MATE or other X11 desktops | Debian package or tarball | EWMH window controls. XComposite supplies preview images when available |
| Sway and compatible Wayland compositors | Debian package or tarball | Layer-shell displays the panel. Window controls require a foreign-toplevel protocol and libxfce4windowing |

The preview was tested in isolated sessions on Ubuntu 26.04, with GNOME Shell 50.1, KWin 6.6.7, Xfwm 4.20, Openbox and Sway. Other listed environments are compatibility targets. KDE and wlroots currently show window titles and controls without thumbnail images. Sway uses a full-screen action in place of unsupported minimize and maximize commands.

The panel leaves the desktop's existing dock and taskbar in place. If two bars overlap, move the original panel to another edge or turn on its auto-hide feature in the desktop's own settings. You can try Lunokray and quit it without logging out of an X11 or layer-shell session.

## GNOME

Download `lunokray@z0ddix322.github.io.shell-extension.zip`. Run the following in the directory containing the ZIP.

```sh
gnome-extensions install ./lunokray@z0ddix322.github.io.shell-extension.zip
```

Sign out and back in so GNOME discovers the extension. Then enable it and open preferences.

```sh
gnome-extensions enable lunokray@z0ddix322.github.io
gnome-extensions prefs lunokray@z0ddix322.github.io
```

The Debian package also includes the extension. If you installed the package, skip the ZIP step. Use only one installation method. If your desktop disables user extensions globally, check the switch in GNOME Extensions.

Press **Ctrl + Alt + Space** to open the launcher. Right-click a running app for its actions. Use the grid button for app groups, and the gear for settings. You can enable **Super + Alt + 1–9** for saved groups. The desktop keeps its own Super key behavior.

To disable the extension, run `gnome-extensions disable lunokray@z0ddix322.github.io`. To remove an installation made from the ZIP, run `gnome-extensions uninstall lunokray@z0ddix322.github.io`.

## Debian or Ubuntu

From the directory containing the package, install with your package manager.

```sh
sudo apt install ./lunokray_0.1.0_amd64.deb
```

For the standalone panel, launch **Lunokray** from the application menu or run `lunokray`. Launching it again opens Settings. For GNOME, follow the enable step above after signing in again.

On Sway, install `gir1.2-libxfce4windowing-0.0` where available. On KDE Wayland, allow KWin scripting in your session if your policy permits it. The panel loads a temporary script through KWin's D-Bus service and unloads it at exit. No KWin configuration files are changed. If window tracking is unavailable, the launcher and other sections can still be used.

Quit the standalone panel from Quick settings or with `lunokray --quit`. To remove the package, turn off **Start at sign-in** if you enabled it, then run `sudo apt remove lunokray`.

## Other distributions and portable use

Install the native dependencies for your desktop. Ubuntu and Debian package names are shown here for reference.

| Feature | Dependencies |
| --- | --- |
| Standalone panel | Python 3.10+, PyGObject, GTK 3, Pycairo, GObject Cairo bindings and SVG support (`python3-gi python3-gi-cairo gir1.2-gtk-3.0 librsvg2-common`) |
| X11 controls, reserved screen space and shortcuts | `gir1.2-wnck-3.0 python3-xlib` |
| Layer-shell on Wayland | `gir1.2-gtklayershell-0.1` |
| wlroots window list | `gir1.2-libxfce4windowing-0.0` with a compatible compositor |
| Volume and output switching | `pactl` from `pulseaudio-utils` or `wpctl` from WirePlumber |
| Network, battery and media status | NetworkManager, UPower and an MPRIS-compatible player |

```sh
tar -xzf Lunokray-Linux-x86_64.tar.gz
cd Lunokray-0.1.0
./lunokray --diagnose
./lunokray
```

Keep the extracted directory in a permanent location before enabling **Start at sign-in**. To remove a portable copy, turn off that setting, quit the panel and remove its directory.

## Using the standalone panel

- Click the moon or magnifier to search. Press Enter to open the first result. The folder button beside a file opens its containing directory.
- Right-click an app to pin or unpin it. Drag pinned apps to change the order. The launcher and installed desktop entries are supported drag sources. A dropped shortcut must already be registered in the desktop's app catalog.
- Hover over an icon for window controls. Click an active single-window app to minimize it when supported. Click again to restore. A group opens its window list.
- Click the music section to choose an MPRIS player. Middle-click to pause or resume. Playback and previous or next depend on the player.
- Scroll on the speaker to change volume, middle-click to mute, or click to choose an output. A battery indicator appears when UPower reports a battery.
- Click the clock for a calendar and local notes. Click the grid for up to nine groups of apps.
- Right-click the panel background or use **Quick settings → Look and behavior**. Try a palette, adjust an individual section and choose **Apply** or **Cancel**. The language follows your system by default. You can also choose English, Russian or Simplified Chinese.
- **Keep windows above the bar** requests reserved work area. Turn it off for an overlay. Full-screen detection depends on the window manager. X11 can reserve a bottom edge only where that edge lies at the bottom of the root screen.

| Action | X11 shortcut when available | Command for desktop shortcut settings |
| --- | --- | --- |
| Launcher | Ctrl + Alt + Space | `lunokray --launcher` |
| Settings | Ctrl + Alt + , | `lunokray --settings` |
| App group 1 through 9 | Bind in your desktop | `lunokray --workspace 1` |
| Exit | Ctrl + Alt + F12 | `lunokray --quit` |

Add `./` to these commands when running from the portable directory. On Wayland, bind shortcuts in the compositor. The panel leaves existing global shortcuts alone.

## Local data and limits

The standalone panel is built with Python and GTK 3. The GNOME extension uses JavaScript in GNOME Shell. Both use the same local Rust search engine.

The standalone panel stores preferences, pins, app groups and notes in `$XDG_CONFIG_HOME/lunokray/settings.json`, normally `~/.config/lunokray/settings.json`. Its optional startup entry is `~/.config/autostart/io.github.z0ddix322.Lunokray.desktop`. GNOME uses its own settings under `/org/gnome/shell/extensions/lunokray/`. The two configurations are independent.

Rust searches filenames and directory names on accessible local volumes. It skips system, temporary and hidden directories, network mounts and symbolic links. Switch to **Home folder only** or disable file search in Settings. Each query is bounded to keep the panel responsive, so results on large disks can be incomplete. No persistent file index is created. The panel reads local player information and does not upload searches or screenshots.

This first preview focuses on the taskbar. Windows-specific Explorer menus, notification replacement, browser picture-in-picture, animated wallpapers, system cursors and native tray integration are outside this release.

## Build and test

Start in the repository's `linux` directory. The Linux search tool requires Rust 1.80 or later, with no external crates. Packaging requires Python 3.10+, `glib-compile-schemas` and optionally `dpkg-deb`. Build on a machine matching the desired architecture.

```sh
cargo test --manifest-path core/Cargo.toml --locked --offline --jobs 1
python3 -B -m unittest discover -s tests -p 'test_*.py'
node --experimental-default-type=module --test gnome/tests/model.test.mjs
python3 build.py --deb
```

Omit `--deb` for a portable archive and a GNOME extension only. Artifacts and `SHA256SUMS` go to `linux/dist`. Use `sha256sum -c SHA256SUMS` to check all downloads placed together. A local prebuilt Rust binary can be passed via `--core /absolute/path/to/lunokray-core`.


The GTK geometry test is opt-in. Use a disposable X11 or layer-shell desktop with its own session bus and a display at least 1024 pixels wide. In that session, run `LUNOKRAY_TEST_DESKTOP=1 python3 -B -m unittest discover -s tests -p test_panel.py`. The test opens and closes five panels and checks for movement during clock ticks, track changes and height adjustments. [GNOME Shell test instructions](https://github.com/z0ddix322/Lunokray/blob/linux-v0.1.0/linux/gnome/tests/readme.md).
