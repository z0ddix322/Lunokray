import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import St from 'gi://St';
import * as DND from 'resource:///org/gnome/shell/ui/dnd.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {action, add, appIcon, box, button, icon, label, scrollStep, titleRow, tool} from './ui.js';
import {dropPosition, searchable} from './model.js';

const MASK = St.ButtonMask.ONE | St.ButtonMask.TWO | St.ButtonMask.THREE;

export function catalog(shell) {
    return shell.appSystem.get_installed()
        .filter(info => info.should_show() && shell.parental.shouldShowApp(info))
        .map(info => {
            const app = shell.appSystem.lookup_app(info.get_id());
            const name = info.get_display_name();
            const match = searchable([name, info.get_id(), ...(info.get_keywords?.() ?? [])].join(' '));
            return {app, name, label: searchable(name), match};
        })
        .filter(item => item.app)
        .sort((a, b) => a.name.localeCompare(b.name));
}

export function visibleWindows(app) {
    return app.get_windows().filter(win => !win.skip_taskbar && win.get_workspace());
}

export function collectApps(shell) {
    const {appSystem, pins, parental} = shell;
    const items = new Map();
    for (const id of pins) {
        const app = appSystem.lookup_app(id);
        if (app && parental.shouldShowApp(app.get_app_info()))
            items.set(id, app);
    }
    const running = appSystem.get_running()
        .filter(app => !items.has(app.get_id()) && visibleWindows(app).length)
        .sort((a, b) => a.get_name().localeCompare(b.get_name()));
    for (const app of running)
        items.set(app.get_id(), app);
    return [...items.values()];
}

export function activate(app, newWindow = false) {
    if (newWindow && app.can_open_new_window())
        app.open_new_window(-1);
    else
        app.activate();
}

function raise(win) {
    if (!win.get_workspace())
        return;
    if (win.minimized)
        win.unminimize();
    Main.activateWindow(win);
}

function toggleApp(app) {
    const windows = visibleWindows(app);
    if (!windows.length) {
        activate(app);
        return;
    }
    const active = windows.find(w => w.has_focus() || w.appears_focused);
    if (active && !active.minimized && active.can_minimize())
        active.minimize();
    else
        raise(windows[0]);
}

function maximize(window) {
    // Mutter 49+ uses no direction argument for a full maximize.
    if (typeof window.is_maximized === 'function')
        window.is_maximized() ? window.unmaximize() : window.maximize();
    else if (window.get_maximized() === Meta.MaximizeFlags.BOTH)
        window.unmaximize(Meta.MaximizeFlags.BOTH);
    else
        window.maximize(Meta.MaximizeFlags.BOTH);
}

function thumb(win, app, s) {
    const frame = new St.Bin({width: 122 * s, height: 72 * s, y_align: Clutter.ActorAlign.CENTER});
    const source = win.get_compositor_private();
    if (source && source.width > 0 && source.height > 0) {
        const fit = Math.min(1, frame.width / source.width, frame.height / source.height);
        frame.set_child(new Clutter.Clone({
            source,
            width: Math.max(1, Math.round(source.width * fit)),
            height: Math.max(1, Math.round(source.height * fit)),
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        }));
    } else {
        frame.set_child(appIcon(app, 36));
    }
    return frame;
}

function windowRow(view, win, app) {
    const {t} = view.shell;
    const done = callback => () => {
        view.close();
        if (win.get_workspace())
            callback();
    };
    const activateWindow = done(() => raise(win));
    const getTitle = () => win.get_title() || app.get_name();
    const row = box(false, 'lk-line lk-card');
    const actions = box(false, 'lk-tight');
    const text = label(getTitle(), 'lk-bold', true);
    const title = button(getTitle(), text, activateWindow, 'lk-option');
    title.x_expand = true;
    const preview = button(getTitle(), thumb(win, app, view.scale), activateWindow, 'lk-preview');
    add(row, preview, add(box(true, 'lk-tight', {
        x_expand: true, y_align: Clutter.ActorAlign.CENTER,
    }), title, actions));
    if (win.minimized || win.can_minimize()) {
        add(actions, win.minimized
            ? tool(t('restore'), 'window-restore-symbolic', activateWindow)
            : tool(t('minimize'), 'window-minimize-symbolic', done(() => win.minimize())));
    }
    if (win.can_maximize()) {
        const full = win.maximized_horizontally && win.maximized_vertically;
        add(actions, tool(t(full ? 'restore' : 'maximize'),
            full ? 'window-restore-symbolic' : 'window-maximize-symbolic', done(() => {
                raise(win);
                maximize(win);
            })));
    }
    if (win.can_close())
        add(actions, tool(t('close'), 'window-close-symbolic', done(() => win.delete(global.get_current_time()))));

    view.watch(win, 'notify::title', () => {
        text.text = getTitle();
        title.accessible_name = text.text;
    });
    view.watch(win, 'unmanaged', () => view.close());
    return row;
}

export function showApp(view, app, controls) {
    const {body, shell} = view;
    const {t, pins} = shell;
    const windows = visibleWindows(app);
    if (!windows.length && !controls) {
        add(body, label(app.get_name(), 'lk-bold'));
        return;
    }
    if (windows.length > 1)
        add(body, label(t('windows') + ' · ' + windows.length, 'lk-caption'));
    for (const win of windows)
        add(body, windowRow(view, win, app));
    if (!controls)
        return;

    const id = app.get_id();
    const index = pins.indexOf(id);
    const choose = fn => () => {
        view.close();
        fn();
    };
    if (!windows.length || app.can_open_new_window()) {
        add(body, action(t(windows.length ? 'newWindow' : 'open'), 'window-new-symbolic',
            choose(() => activate(app, true))));
    }
    if (app.is_window_backed())
        return;

    const pin = action(t(index < 0 ? 'pin' : 'unpin'), 'starred-symbolic',
        choose(() => shell.pin(id, index < 0 ? pins.length : null)));
    pin.x_expand = true;
    const row = add(box(false, 'lk-tight'), pin);
    if (index > 0)
        add(row, tool(t('left'), 'go-previous-symbolic', choose(() => shell.pin(id, index - 1))));
    if (index >= 0 && index < pins.length - 1)
        add(row, tool(t('right'), 'go-next-symbolic', choose(() => shell.pin(id, index + 1))));
    add(body, row);
    const info = app.get_app_info();
    for (const name of (info?.list_actions() ?? []).slice(0, 6)) {
        if (name === 'new-window')
            continue;
        const text = info.get_action_name(name);
        if (text)
            add(body, action(text, 'go-next-symbolic',
                choose(() => app.launch_action(name, global.get_current_time(), -1))));
    }
}

export function makeDragSource(actor, app, shell, size) {
    if (app.is_window_backed()) {
        actor._delegate = {app};
        return;
    }
    actor._delegate = {
        app,
        getDragActor: () => appIcon(app, size),
        getDragActorSource: () => actor,
    };
    const drag = DND.makeDraggable(actor, {dragActorOpacity: 225, dragActorMaxSize: 64});
    drag.connect('drag-begin', () => {
        if (!shell.dead)
            shell.dragStart(actor);
    });
    drag.connect('drag-end', () => {
        if (!shell.dead)
            shell.dragEnd();
    });
}

export function dropTarget(actor, shell, target = null) {
    const valid = source => {
        const app = source?.app;
        return app && typeof app.get_id === 'function' && shell.appSystem.lookup_app(app.get_id()) === app;
    };
    actor._delegate ??= {};
    actor._delegate.handleDragOver = source => {
        if (!valid(source))
            return DND.DragMotionResult.CONTINUE;
        shell.dragMark(target ? actor : null);
        return shell.pins.includes(source.app.get_id())
            ? DND.DragMotionResult.MOVE_DROP : DND.DragMotionResult.COPY_DROP;
    };
    actor._delegate.acceptDrop = (source, _clone, x) => {
        if (!valid(source))
            return false;
        const id = source.app.get_id();
        const to = shell.pins.indexOf(target);
        const boundary = to < 0 ? shell.pins.length : to + Number(x >= actor.width / 2);
        const index = dropPosition(shell.pins, id, boundary);
        // Keep both actors alive until the Shell finishes dispatching the drop.
        shell.after('pin', 0, () => {
            shell.popup?.close();
            shell.dragMark(null);
            shell.pin(id, index);
        });
        return true;
    };
}

export function appButton(bar, app) {
    const {shell, caps, scale: s} = bar;
    const id = app.get_id();
    const windows = visibleWindows(app);
    const markers = [];
    const texture = appIcon(app, caps.icon);
    texture.set_pivot_point(0.5, 0.5);
    texture.x_align = texture.y_align = Clutter.ActorAlign.CENTER;
    const stack = new St.Widget({
        layout_manager: new Clutter.BinLayout(),
        width: caps.step * s, height: (caps.height - 2) * s,
    });
    stack.add_child(texture);
    if (windows.length) {
        const dots = box(false, 'lk-progress', {
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.END,
            margin_bottom: 2 * s,
        });
        for (let i = 0; i < Math.min(windows.length, 3); i++) {
            const marker = new St.Widget({height: 3 * s});
            markers.push(marker);
            add(dots, marker);
        }
        stack.add_child(dots);
    }
    const item = button(app.get_name(), stack, (key, source) => {
        if (shell.dragging)
            return;
        shell.cancel('hover');
        if (key === 3) {
            bar.open('app-' + id, source, 394, view => showApp(view, app, true));
            return;
        }
        shell.popup?.close();
        if (key === 2 || (global.get_pointer()[2] & Clutter.ModifierType.SHIFT_MASK))
            activate(app, true);
        else
            toggleApp(app);
    }, 'lk-tile', MASK);
    if (markers.length) {
        let focused;
        item._refreshFocus = () => {
            const active = visibleWindows(app).some(win => win.has_focus() || win.appears_focused);
            if (active === focused)
                return;
            focused = active;
            const {theme} = shell.skins.apps;
            const color = active ? (theme.bright === shell.accent.bright ? theme.ink : shell.accent.hex)
                : theme.muted;
            markers.forEach((marker, index) => {
                marker.width = (active && index === 0 ? Math.round(caps.icon / 2.4) : 4) * s;
                marker.style = 'border-radius: 2px; background-color: ' + color + ';';
            });
        };
        item._refreshFocus();
    }
    item.connect('notify::hover', () => {
        if (shell.dead || !bar.owns(item) || shell.dragging)
            return;
        if (shell.opts.animate) {
            const factor = item.hover ? 1.09 : 1;
            texture.ease({
                scale_x: factor, scale_y: factor, translation_y: item.hover ? -2 * s : 0,
                duration: 120, mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            });
        }
        if (shell.popup?.anchor === item)
            shell.popup.updateHover();
        shell.cancel('hover');
        if (!item.hover || !shell.opts.previews || (shell.popup && !shell.popup.preview))
            return;
        shell.after('hover', shell.popup ? 105 : 330, () => {
            if (!bar.owns(item) || shell.dragging || !item.hover || (shell.popup && !shell.popup.preview))
                return;
            if (shell.popup?.anchor !== item)
                bar.open('peek-' + id, item, windows.length ? 394 : 216,
                    view => showApp(view, app, false), true);
        });
    });
    item.connect('scroll-event', (_, event) => {
        const list = visibleWindows(app);
        const direction = scrollStep(event);
        if (list.length && direction) {
            const focused = list.findIndex(win => win.has_focus());
            const next = focused === -1 ? 0 : (focused + direction + list.length) % list.length;
            shell.popup?.close();
            raise(list[next]);
        }
        return Clutter.EVENT_STOP;
    });
    makeDragSource(item, app, shell, caps.icon);
    dropTarget(item, shell, id);
    return item;
}

export function overflow(view, apps) {
    add(view.body, titleRow(view, view.shell.t('more')));
    for (const app of apps) {
        const content = add(box(false, 'lk-line'), appIcon(app, 24), label(app.get_name(), '', true));
        add(view.body, button(app.get_name(), content, key => {
            const bar = view.bar;
            const anchor = view.anchor;
            view.close();
            if (key === 3)
                bar.open('app-' + app.get_id(), anchor, 394, pop => showApp(pop, app, true));
            else
                toggleApp(app);
        }, 'lk-option', St.ButtonMask.ONE | St.ButtonMask.THREE));
    }
}
